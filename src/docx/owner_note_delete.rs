//! Deleting a footnote or endnote reference from the Word page view deletes its note, as in
//! Word (F-w-note-insert). The light text edit refuses a deletion over a reference
//! ([`super::para_edit::ParaRefusal::Note`]); the viewer then sends the same edit here as one
//! owner write, undone from its revision snapshot (the reference and the note come back
//! together).
//!
//! The edit is a pure deletion of the viewer's text (labels included). A deletion that cuts a
//! label (Backspace after "12" removes only "2") takes the whole label. Each reference in the
//! range is removed (its run too when nothing else is in it); its note is removed from the
//! notes part unless another reference to it is left in the document (a shared note stays).
//! The text of the range around the labels is then deleted by the light text edit. Body
//! paragraphs only: in a note, the note's own mark stays refused.

use crate::verifier::xml::Node;

use super::para_edit::{
    edit_text_in, inspect, paragraph_path, text_diff, LayoutText, ParaError, ParaRefusal,
};
use super::para_notes::{fit_para, NOTE_CH};
use super::para_split::{at_mut, done};
use super::text::{at_path_mut, segments};
use super::{attr, target, Document};
use crate::edit_docx::DocEdited;
use crate::verifier::xml::El;

/// References deleted with their notes.
pub struct NoteRefsDeleted {
    pub edited: DocEdited,
    /// The removed notes, as (`footnote` | `endnote`, id); a shared note is not listed.
    pub notes: Vec<(String, String)>,
    /// Where the caret goes: the start of the deleted range (viewer text).
    pub caret: usize,
    /// The paragraph's text as the viewer reads it after the edit (old labels kept).
    pub text: String,
}

/// Deletes the text of body paragraph `index` (read as `expected`) so that it reads `new`,
/// where the deletion covers at least one note reference; see the module docs.
pub fn delete_note_refs(
    input: &[u8],
    index: u32,
    expected: &str,
    new: &str,
) -> Result<NoteRefsDeleted, ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    if !matches!(doc.scope, target::ParaScope::Body) {
        return Err(ParaRefusal::Note.into());
    }
    let blocks_before = doc.report_blocks()?;
    let (a, b, ins) = text_diff(expected, new);
    if !ins.is_empty() || a >= b {
        return Err(ParaRefusal::Note.into());
    }
    let path = paragraph_path(&mut doc, index)?;
    let (removed, mid, after) = {
        let block = doc.block_mut(path[0])?;
        let p = at_mut(block, &path[1..])?;
        inspect(p, expected)?;
        let fit = fit_para(p, expected)?;
        let lt = LayoutText::of(p);
        let inner: Vec<char> = lt.text.chars().collect();
        // Each reference: inner index and its label's outer range.
        let refs: Vec<(usize, usize, usize)> = inner
            .iter()
            .enumerate()
            .filter(|(_, &c)| c == NOTE_CH)
            .map(|(k, _)| (k, fit.outer(k), fit.outer(k + 1)))
            .collect();
        let (mut a, mut b) = (a, b);
        loop {
            let (a0, b0) = (a, b);
            for &(_, s, e) in &refs {
                let hit = if s < e {
                    s < b && a < e
                } else {
                    a <= s && s < b
                };
                if hit {
                    a = a.min(s);
                    b = b.max(e);
                }
            }
            if (a, b) == (a0, b0) {
                break;
            }
        }
        let gone: Vec<(usize, usize, usize)> = refs
            .iter()
            .copied()
            .filter(|&(_, s, e)| {
                if s < e {
                    a <= s && e <= b
                } else {
                    a <= s && s < b
                }
            })
            .collect();
        if gone.is_empty() {
            return Err(ParaRefusal::Note.into());
        }
        let outer: Vec<char> = expected.chars().collect();
        let after: String = outer[..a].iter().chain(&outer[b..]).collect();
        let mid: String = outer
            .iter()
            .enumerate()
            .filter(|(o, _)| !gone.iter().any(|&(_, s, e)| s <= *o && *o < e))
            .map(|(_, c)| c)
            .collect();
        // Remove the references, last first (indexes stay valid).
        let mut removed = Vec::new();
        for &(k, _, _) in gone.iter().rev() {
            let r = lt.at(k);
            let (_, segs) = segments(p);
            let seg = segs
                .iter()
                .find(|s| s.start == r && s.len == 1 && !s.is_text)
                .cloned()
                .ok_or(ParaRefusal::Unsupported("note-ref-not-found"))?;
            let container = at_path_mut(p, &seg.path);
            let Some(Node::El(run)) = container.children.get_mut(seg.run) else {
                return Err(ParaRefusal::Unsupported("note-ref-not-found").into());
            };
            let Some(Node::El(x)) = run.children.get(seg.item) else {
                return Err(ParaRefusal::Unsupported("note-ref-not-found").into());
            };
            let kind = match x.local() {
                "footnoteReference" => "footnote",
                "endnoteReference" => "endnote",
                _ => return Err(ParaRefusal::Note.into()),
            };
            let id = attr(x, "id").unwrap_or_default().to_string();
            run.children.remove(seg.item);
            let empty = !run
                .children
                .iter()
                .any(|n| matches!(n, Node::El(e) if e.local() != "rPr"));
            if empty {
                container.children.remove(seg.run);
            }
            removed.push((kind.to_string(), id));
        }
        let left = LayoutText::of(p)
            .text
            .chars()
            .filter(|&c| c == NOTE_CH)
            .count();
        if left + gone.len() != refs.len() {
            return Err(ParaRefusal::Unsupported("note-ref-remove-mismatch").into());
        }
        (removed, mid, after)
    };
    // The rest of the range (text around the labels).
    if mid != after {
        edit_text_in(&mut doc, index, &mid, &after, None)?;
    }
    // The notes no reference points to any more.
    let main = doc.main.clone();
    let mut parts = Vec::new();
    let mut notes = Vec::new();
    for (kind, id) in removed {
        let tag = format!("{kind}Reference");
        if count_refs(&doc.doc(&main)?.root, &tag, &id, 0) > 0 {
            continue;
        }
        let rel_kind = format!("{kind}s");
        let Some(part) = doc
            .rels_of(&main)?
            .into_iter()
            .find(|r| r.kind == rel_kind && !r.external)
            .map(|r| r.target)
        else {
            continue;
        };
        if !doc.has_part(&part) {
            continue;
        }
        let root = &mut doc.doc(&part)?.root;
        if let Some(i) = target::note_index(root, &id) {
            let ci = crate::opc::el_index(root, i).unwrap_or(root.children.len());
            root.children.remove(ci);
            doc.touch(&part);
            if !parts.contains(&part) {
                parts.push(part);
            }
            notes.push((kind, id));
        }
    }
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!(
            "deleted note references in paragraph {} ({} notes removed)",
            index + 1,
            notes.len()
        ),
    )?;
    edited.scope.stories.extend(parts);
    edited.bytes = doc.save()?;
    Ok(NoteRefsDeleted {
        edited,
        notes,
        caret: new_caret(expected, &after),
        text: after,
    })
}

/// The start of the deleted range.
fn new_caret(old: &str, new: &str) -> usize {
    text_diff(old, new).0
}

fn count_refs(e: &El, tag: &str, id: &str, depth: usize) -> usize {
    if depth > 64 {
        return 0;
    }
    let own = usize::from(e.local() == tag && attr(e, "id") == Some(id));
    own + e
        .els()
        .map(|c| count_refs(c, tag, id, depth + 1))
        .sum::<usize>()
}

#[cfg(test)]
#[path = "owner_note_delete_tests.rs"]
mod tests;
