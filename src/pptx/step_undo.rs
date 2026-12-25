//! Undo of an agent's write to a slide deck, place by place (accept and undo of agent changes
//! for slides). Pure: it works on byte versions in memory and reads no file. The places are the
//! ones [`super::step_diff`] lists for the write (`pre` → `post`); slides are found by their
//! stable id and shapes by their id on the slide, so slides moved since do not matter:
//!
//! * a shape whose text changed gets its text body (`p:txBody`) from `pre` back (a table, its
//!   whole frame);
//! * a shape the agent added is removed;
//! * a shape the agent removed is inserted again, from `pre`, at its old place in the tree.
//!
//! Its animations come back, too, when the slide's are still the ones the write left; otherwise a
//! line of [`Undone::applied`] says that they did not.
//!
//! A place is *pending* while the current deck still holds what the agent wrote there (the
//! shape text, or the shape still absent) and *superseded* otherwise. A removed or added slide
//! is not undoable here (`undoable` is false on its places, see [`ShapeChange::undoable`]), and
//! neither are shapes whose old XML needs relationships. Nothing here touches the file: the
//! host writes the result through the owner write path (verification gate, revision, atomic
//! write).

use std::collections::btree_map::{BTreeMap, Entry};

use crate::verifier::xml::{El, Node};

use super::ops::DeckScope;
use super::shapes::{at, at_mut, find, sp_tree, sp_tree_mut, ShapeSel};
use super::step_diff::{pptx_step_diff, shape_text, DeckTexts, ShapeChange, ShapeOp};
use super::text::paragraphs;
use super::timing::{bring_back, record_gone, record_text, shape_ids};
use super::{Deck, EResult};

/// The key the review marks and the pane use for a place: slide id and shape id.
pub fn key_of(c: &ShapeChange) -> String {
    match c.shape_id {
        Some(id) => format!("{}:{id}", c.slide_id),
        None => format!("{}:-", c.slide_id),
    }
}

/// Whether the deck whose shape texts are `current` still holds what the write left at `c`.
pub fn holds(current: &DeckTexts, c: &ShapeChange) -> bool {
    let slide = current.get(&c.slide_id);
    let Some(id) = c.shape_id else {
        return slide.is_none();
    };
    match c.op {
        ShapeOp::Changed | ShapeOp::Added => {
            slide.and_then(|s| s.get(&id)).is_some_and(|t| *t == c.new)
        }
        ShapeOp::Removed => slide.is_some_and(|s| !s.contains_key(&id)),
        ShapeOp::SlideRemoved => slide.is_none(),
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

/// An undo done in memory: the package and what the verification gate needs, with what went
/// back and what did not.
pub struct Undone {
    /// The deck after the undo.
    pub bytes: Vec<u8>,
    /// What the undo declares it changes.
    pub scope: DeckScope,
    /// One line per step done, and one for each shape whose animations did not come back.
    pub applied: Vec<String>,
    /// `(job index, place key)` of the places put back.
    pub undone: Vec<(usize, String)>,
    /// `(job index, place key)` of the places the deck no longer holds.
    pub superseded: Vec<(usize, String)>,
}

fn sel(id: u32) -> ShapeSel {
    ShapeSel {
        shape_id: Some(id),
        ..Default::default()
    }
}

/// The shape `id` of slide `slide_id` in `deck`: its element and where it is, if it is there.
fn shape_in(
    deck: &mut Deck,
    slide_id: u32,
    id: u32,
) -> EResult<Option<(El, super::shapes::Found, String)>> {
    let Ok(slide) = deck.slide_by_id(slide_id) else {
        return Ok(None);
    };
    let root = &deck.doc(&slide.part)?.root;
    let Ok(found) = find(root, &sel(id)) else {
        return Ok(None);
    };
    let el = at(sp_tree(root)?, &found.path).ok_or("shape path")?.clone();
    Ok(Some((el, found, slide.part)))
}

fn is_tx(n: &Node) -> bool {
    matches!(n, Node::El(e) if e.local() == "txBody")
}

/// Puts the text of `old` into `el`: a frame as a whole, a shape its text body.
fn put_text(el: &mut El, old: &El) {
    if el.local() == "graphicFrame" || old.local() == "graphicFrame" {
        *el = old.clone();
        return;
    }
    let tx = old.child("txBody").cloned();
    match (el.children.iter().position(is_tx), tx) {
        (Some(i), Some(t)) => el.children[i] = Node::El(t),
        (Some(i), None) => {
            el.children.remove(i);
        }
        (None, Some(t)) => {
            let at = old
                .children
                .iter()
                .position(is_tx)
                .unwrap_or(0)
                .min(el.children.len());
            el.children.insert(at, Node::El(t));
        }
        (None, None) => {}
    }
}

/// The paragraphs of a shape's own text; none for a frame, whose cells have texts of their own.
fn own_paragraphs(e: &El) -> Vec<String> {
    e.child("txBody").map(paragraphs).unwrap_or_default()
}

/// Undoes one place; `false` when the deck no longer holds what the agent wrote there.
fn apply(deck: &mut Deck, pre: &mut Deck, c: &ShapeChange, scope: &mut DeckScope) -> EResult<bool> {
    let id = c.shape_id.ok_or("a removed slide cannot be put back")?;
    let now = shape_in(deck, c.slide_id, id)?;
    let part = match (c.op, now) {
        (ShapeOp::Changed, Some((cur, found, part))) if shape_text(&cur) == c.new => {
            let (old, ..) = shape_in(pre, c.slide_id, id)?.ok_or("the old shape is missing")?;
            let el = at_mut(sp_tree_mut(&mut deck.doc(&part)?.root)?, &found.path)
                .ok_or("shape path")?;
            put_text(el, &old);
            let texts = (own_paragraphs(&cur), own_paragraphs(el));
            scope.shape(c.slide_id, found.top_id);
            if !texts.0.is_empty() && !texts.1.is_empty() {
                let at = (c.slide_id, part.as_str());
                record_text(deck, scope, at, id, (&texts.0, &texts.1))?;
            }
            part
        }
        (ShapeOp::Added, Some((cur, found, part))) if shape_text(&cur) == c.new => {
            let (last, parent_path) = found.path.split_last().ok_or("shape path")?;
            let before = shape_ids(&deck.doc(&part)?.root);
            let parent = at_mut(sp_tree_mut(&mut deck.doc(&part)?.root)?, parent_path)
                .ok_or("shape path")?;
            parent.children.remove(*last);
            scope.shape(c.slide_id, found.top_id);
            record_gone(deck, scope, (c.slide_id, &part), &before)?;
            part
        }
        (ShapeOp::Removed, None) => {
            let Ok(slide) = deck.slide_by_id(c.slide_id) else {
                return Ok(false);
            };
            let (old, found, _) =
                shape_in(pre, c.slide_id, id)?.ok_or("the old shape is missing")?;
            let tree = sp_tree_mut(&mut deck.doc(&slide.part)?.root)?;
            let floor = tree
                .children
                .iter()
                .rposition(
                    |n| matches!(n, Node::El(e) if matches!(e.local(), "nvGrpSpPr" | "grpSpPr")),
                )
                .map_or(0, |i| i + 1);
            let at = found
                .path
                .first()
                .copied()
                .unwrap_or(usize::MAX)
                .clamp(floor, tree.children.len());
            tree.children.insert(at, Node::El(old));
            scope.shape(c.slide_id, id);
            slide.part
        }
        _ => return Ok(false),
    };
    deck.touch(&part);
    Ok(true)
}

fn slide_root(deck: &mut Deck, slide_id: u32) -> EResult<Option<El>> {
    let Ok(slide) = deck.slide_by_id(slide_id) else {
        return Ok(None);
    };
    Ok(Some(deck.doc(&slide.part)?.root.clone()))
}

/// Brings the animations of a place back that [`apply`] undid; `was`: its slide before the undo.
/// The shape whose animations did not come back.
fn left_still(
    (deck, pre, post): (&mut Deck, &mut Deck, &mut Deck),
    c: &ShapeChange,
    was: &El,
    scope: &mut DeckScope,
) -> EResult<Option<u32>> {
    let Some(id) = c.shape_id else {
        return Ok(None);
    };
    if c.op == ShapeOp::Added {
        return Ok(None);
    }
    let (Some(after), Ok(old)) = (slide_root(post, c.slide_id)?, pre.slide_by_id(c.slide_id))
    else {
        return Ok(None);
    };
    let part = deck.slide_by_id(c.slide_id)?.part;
    let at = (c.slide_id, part.as_str());
    let back = bring_back(deck, scope, at, id, (pre, &old.part), (was, &after))?;
    Ok((!back).then_some(id))
}

/// Undoes the wanted places of `jobs` (newest write first) in `current`, in one deck session
/// so the verification gate sees one change set against `current`.
pub fn undo(current: &[u8], jobs: &[Job]) -> EResult<Undone> {
    let mut deck = Deck::open(current.to_vec())?;
    let mut scope = DeckScope::default();
    let (mut undone, mut superseded, mut still) = (vec![], vec![], vec![]);
    for (ji, job) in jobs.iter().enumerate() {
        let wanted =
            |c: &ShapeChange| c.undoable && job.keys.is_none_or(|k| k.contains(&key_of(c)));
        let changes: Vec<ShapeChange> = pptx_step_diff(job.pre, job.post)?
            .into_iter()
            .filter(wanted)
            .collect();
        if changes.is_empty() {
            continue;
        }
        let mut pre = Deck::open(job.pre.to_vec())?;
        let mut post = Deck::open(job.post.to_vec())?;
        let mut was: BTreeMap<u32, Option<El>> = BTreeMap::new();
        let mut done = vec![];
        for c in changes {
            let key = key_of(&c);
            if let Entry::Vacant(slot) = was.entry(c.slide_id) {
                slot.insert(slide_root(&mut deck, c.slide_id)?);
            }
            if apply(&mut deck, &mut pre, &c, &mut scope)? {
                undone.push((ji, key));
                done.push(c);
            } else {
                superseded.push((ji, key));
            }
        }
        // After all places: an animation needs the old text of every shape it names.
        for c in &done {
            let Some(Some(was)) = was.get(&c.slide_id) else {
                continue;
            };
            let decks = (&mut deck, &mut pre, &mut post);
            if let Some(id) = left_still(decks, c, was, &mut scope)? {
                still.push(format!("the animation of shape {id} did not come back"));
            }
        }
    }
    let mut applied = vec![format!("undid {} agent change(s)", undone.len())];
    applied.extend(still);
    Ok(Undone {
        bytes: deck.save()?,
        scope,
        applied,
        undone,
        superseded,
    })
}

#[cfg(test)]
#[path = "step_undo_tests.rs"]
mod tests;
