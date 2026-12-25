//! Enter and Backspace/Delete across a paragraph mark in the Word page view:
//! split one paragraph in two at a character offset, or merge a paragraph with the next
//! one. Same rules as the light text edit ([`super::para_edit`]): both paragraphs must hold only
//! plain runs (body or a plain table cell), read as the layout reads them; refused otherwise,
//! with nothing changed.
//!
//! Split: the runs before the offset stay in the paragraph (its element, attributes and
//! properties kept), the runs after it move to a new paragraph right after it with a copy of
//! the paragraph properties (style, numbering, indents). A run cut by the offset is split
//! into two runs with the same properties; an offset strictly inside a hyperlink is refused.
//! A paragraph ending a section (`w:sectPr` in its properties) keeps the section mark on its
//! second half, as Word does (the mark belongs to the section's last paragraph): the original
//! element holds the second half and the new paragraph before it the first, so the
//! verification gate sees the same section properties on the same block (F-w-edit WE1). A
//! note reference is never cut (`para_notes`). When the second paragraph is empty,
//! its mark takes the formatting of
//! the run before the offset, so text typed there looks like the text before it.
//!
//! A page or column break in the paragraph stays in place: a split right before it moves it
//! to the second paragraph (multi-column sections).
//!
//! Merge: the runs of the next paragraph move to the end of the paragraph, which keeps its
//! properties; the next paragraph is removed. Only siblings (two body paragraphs in a row, or
//! two in the same table cell) merge. A section's last paragraph joins its previous one (the
//! joined paragraph keeps the section mark and takes the first one's properties, the inverse
//! of a split) and the next one as Word does: its runs move into the next paragraph, which
//! keeps its own properties, so the two sections become one.

use crate::verifier::xml::{El, Node};
use crate::xml_chars::{lines, lines_at};

use super::para_content::Mode;
use super::para_edit::{
    boundaries, inspect_in, paragraph_path_tracked, LayoutText, ParaError, ParaRefusal,
};
use super::para_tracked::{check_mark, deletion_edge, props_changed, View};
use super::replace::split_run;
use super::text::segments;
use super::{nth_el_mut, Document};
use crate::edit_docx::DocEdited;
use crate::opc::el_index;

/// A done split: the package for the gate and the two paragraphs' texts.
pub struct ParaSplit {
    pub edited: DocEdited,
    pub first: String,
    pub second: String,
}

/// A done merge: the package for the gate, the merged text and where the junction is
/// (characters).
pub struct ParaMerged {
    pub edited: DocEdited,
    pub text: String,
    pub junction: usize,
}

fn text_of(p: &El) -> String {
    LayoutText::of(p).text
}

pub(super) fn has_sect(p: &El) -> bool {
    p.child("pPr").is_some_and(|x| x.child("sectPr").is_some())
}

/// The element at `path` below body block `path[0]` (the block itself for a one-step path).
pub(super) fn at_mut<'a>(block: &'a mut El, path: &[usize]) -> Result<&'a mut El, ParaError> {
    path.iter()
        .try_fold(block, |e, &i| nth_el_mut(e, i))
        .ok_or_else(|| "paragraph path".into())
}

/// Child index in `p.children` where the text from character `at` starts (the runs from it on
/// move to the second paragraph); a run cut by `at` is split first.
pub(super) fn cut_index(p: &mut El, at: usize, len: usize) -> Result<usize, ParaRefusal> {
    if at >= len {
        return Ok(p.children.len());
    }
    let atoms = super::para_atoms::atoms(p);
    if atoms.touches_field(at, at) {
        return Err(ParaRefusal::Field);
    }
    let segs = segments(p).1;
    // At the start of a wrapper's text (a content control, a link): the cut goes before it.
    let starts = |ci: usize| {
        segs.iter()
            .find(|s| s.path.first() == Some(&ci) && s.len > 0)
            .is_some_and(|s| s.start == at)
    };
    // A field starting here: the cut goes before its first run.
    let (path, inner) = match atoms.fields.iter().find(|f| f.start == at) {
        Some(f) => (f.first.path.clone(), f.first.index),
        None => {
            let seg = segs
                .iter()
                .find(|s| at >= s.start && at < s.start + s.len)
                .ok_or(ParaRefusal::Unsupported("split-no-segment"))?
                .clone();
            if let Some(&ci) = seg.path.first() {
                if starts(ci) {
                    return Ok(ci);
                }
            }
            let off = if seg.is_text { at - seg.start } else { 0 };
            let container = super::text::at_path_mut(p, &seg.path);
            let inner = if split_run(container, seg.run, seg.item, off) {
                seg.run + 1
            } else {
                seg.run
            };
            (seg.path, inner)
        }
    };
    split_path(p, &path, inner)
}

/// Cuts the wrappers on `path` (outermost first) below `parent` before child `inner` of the
/// innermost one, innermost first (a link inside a smart tag becomes two links in two smart
/// tags); the child index of `parent` where the second part starts.
fn split_path(parent: &mut El, path: &[usize], inner: usize) -> Result<usize, ParaRefusal> {
    let Some((&ci, rest)) = path.split_first() else {
        return Ok(inner);
    };
    // Inside a content control's text: not split (its id would be doubled).
    if matches!(&parent.children.get(ci), Some(Node::El(e)) if e.local() == "sdt") {
        return Err(ParaRefusal::Control);
    }
    let k = match parent.children.get_mut(ci) {
        Some(Node::El(w)) => split_path(w, rest, inner)?,
        _ => return Err(ParaRefusal::Unsupported("split-no-segment")),
    };
    split_wrapper(parent, ci, k)
}

/// Cuts the inline wrapper at child `ci` of `p` before its child `inner`: a hyperlink, smart
/// tag, custom XML or bidi wrapper becomes two with the same attributes and properties (Word
/// splits a link the same way); the child index of `p` where the second part starts.
fn split_wrapper(p: &mut El, ci: usize, inner: usize) -> Result<usize, ParaRefusal> {
    let Some(Node::El(w)) = p.children.get_mut(ci) else {
        return Err(ParaRefusal::Unsupported("split-no-segment"));
    };
    match w.local() {
        "hyperlink" | "smartTag" | "customXml" | "dir" | "bdo" => {}
        "sdt" | "sdtContent" => return Err(ParaRefusal::Control),
        "fldSimple" => return Err(ParaRefusal::Field),
        "ins" | "moveTo" => return Err(ParaRefusal::TrackedInside),
        _ => return Err(ParaRefusal::Unsupported("split-in-wrapper")),
    }
    let is_pr = |n: &Node| matches!(n, Node::El(e) if e.local().ends_with("Pr"));
    let content_before = w.children[..inner.min(w.children.len())]
        .iter()
        .any(|n| matches!(n, Node::El(_)) && !is_pr(n));
    if !content_before {
        return Ok(ci);
    }
    if inner >= w.children.len() {
        return Ok(ci + 1);
    }
    let rest = w.children.split_off(inner);
    let mut second = El {
        name: w.name.clone(),
        attrs: w.attrs.clone(),
        children: w.children.iter().filter(|n| is_pr(n)).cloned().collect(),
    };
    second.children.extend(rest);
    p.children.insert(ci + 1, Node::El(second));
    Ok(ci + 1)
}

/// `w:rPr` of the last run of `p` with text, as paragraph-mark properties.
fn last_run_rpr(p: &El) -> Option<El> {
    let (_, segs) = segments(p);
    let s = segs.iter().rev().find(|s| s.len > 0)?;
    let parent = super::text::path_ref(p, &s.path);
    let Some(Node::El(r)) = parent.children.get(s.run) else {
        return None;
    };
    let mut rpr = r.child("rPr")?.clone();
    rpr.children
        .retain(|n| !matches!(n, Node::El(e) if matches!(e.local(), "ins" | "del" | "moveFrom" | "moveTo" | "rPrChange")));
    let keep = rpr.els().next().is_some();
    keep.then_some(rpr)
}

/// Sets the paragraph mark's run properties of `p` (creating `w:pPr` when needed).
pub(super) fn set_mark_rpr(p: &mut El, rpr: El) {
    if p.child("pPr").is_none() {
        p.children.insert(0, Node::El(El::new("w:pPr")));
    }
    let ppr = p.child_mut("pPr").expect("pPr");
    ppr.children
        .retain(|n| !matches!(n, Node::El(e) if e.local() == "rPr"));
    // `w:rPr` comes after the other paragraph properties but before `w:sectPr`/`w:pPrChange`.
    let at = ppr
        .children
        .iter()
        .position(|n| matches!(n, Node::El(e) if matches!(e.local(), "sectPr" | "pPrChange")))
        .unwrap_or(ppr.children.len());
    ppr.children.insert(at, Node::El(rpr));
}

pub(super) fn done(
    doc: &mut Document,
    blocks_before: usize,
    applied: String,
) -> Result<DocEdited, ParaError> {
    let scope = doc.declared_scope();
    let blocks_after = doc.report_blocks()?;
    Ok(DocEdited {
        bytes: Vec::new(),
        untracked: None,
        scope,
        applied: vec![applied],
        blocks_before,
        blocks_after,
    })
}

/// Splits body paragraph `index` (layout index), whose text the viewer read as `expected`,
/// at character offset `at` (a grapheme boundary); see the module docs.
pub fn split_paragraph(
    input: &[u8],
    index: u32,
    expected: &str,
    at: usize,
) -> Result<ParaSplit, ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let (_, first, second_text) = split_in(&mut doc, index, expected, at)?;
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!("split paragraph {} at character {at}", index + 1),
    )?;
    edited.bytes = doc.save()?;
    Ok(ParaSplit {
        edited,
        first,
        second: second_text,
    })
}

/// Enter after typing (WL34): writes body paragraph `index`'s typed `text` (the paragraph read
/// as `expected` before it; `caret` as in [`super::para_edit::edit_paragraph_text_at`]) and
/// splits it at character `at` of `text`, as one edit: one gate, one write, one revision.
/// Characters a file cannot hold are left out; `caret` and `at` count without them.
pub fn split_paragraph_typed(
    input: &[u8],
    index: u32,
    expected: &str,
    text: &str,
    caret: Option<usize>,
    at: usize,
) -> Result<ParaSplit, ParaError> {
    let (caret, at) = (caret.map(|c| lines_at(text, c)), lines_at(text, at));
    let (expected, text) = (&*lines(expected), &*lines(text));
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    if text != expected {
        super::para_edit::edit_text_in(&mut doc, index, expected, text, caret)?;
    }
    let (_, first, second_text) = split_in(&mut doc, index, text, at)?;
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!(
            "edited the text of paragraph {} and split it at character {at}",
            index + 1
        ),
    )?;
    edited.bytes = doc.save()?;
    Ok(ParaSplit {
        edited,
        first,
        second: second_text,
    })
}

/// The split of [`split_paragraph`] inside an open document: the first paragraph's path and
/// the two texts.
pub(super) fn split_in(
    doc: &mut Document,
    index: u32,
    expected: &str,
    at: usize,
) -> Result<(Vec<usize>, String, String), ParaError> {
    if !boundaries(expected).contains(&at) {
        return Err(ParaRefusal::BadText.into());
    }
    let (path, wrapped) = paragraph_path_tracked(doc, index)?;
    let block = doc.block_mut(path[0])?;
    let p = at_mut(block, &path[1..])?;
    check_mark(p, wrapped)?;
    // The viewer's text and offset (the markup view holds deleted text), then the final view.
    let (shown, shown_at) = (expected, at);
    let view = View::of(p, expected)?;
    let side = view.side_at(at);
    let at = view.inner(at)?;
    let expected = view.text.as_str();
    inspect_in(p, expected, Mode::Tracked)?;
    let sect = has_sect(p);
    let fit = super::para_notes::fit_para(p, expected)?;
    let outer = expected;
    let expected = &fit.inner_text(outer);
    let at = super::para_notes::inner_at(&fit, at)?;
    let lt = LayoutText::of(p);
    let r = lt.at(at);
    // At the edge of deleted text the markup view shows: on the side the caret was.
    let edge = side.and_then(|s| deletion_edge(&super::para_atoms::atoms(p), r, s));
    let cut = match edge {
        Some((d, after)) => split_path(p, &d.path, d.index + usize::from(after))?,
        None => cut_index(p, r, lt.run_len)?,
    };
    let mut rest = p.children.split_off(cut);
    // The properties stay first in the first paragraph even when the cut is before them.
    if let Some(i) = rest
        .iter()
        .position(|n| matches!(n, Node::El(e) if e.local() == "pPr"))
    {
        p.children.insert(0, rest.remove(i));
    }
    let mut second = El {
        name: p.name.clone(),
        attrs: vec![],
        children: vec![],
    };
    if let Some(ppr) = p.child("pPr") {
        // A recorded property change stays with the paragraph it was made on.
        let mut ppr = ppr.clone();
        ppr.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "pPrChange"));
        second.children.push(Node::El(ppr));
    }
    second.children.extend(rest);
    if segments(&second).1.iter().all(|s| s.len == 0) {
        if let Some(rpr) = last_run_rpr(p) {
            set_mark_rpr(&mut second, rpr);
        }
    }
    let (first, second_text) = (text_of(p), text_of(&second));
    let chars: Vec<char> = expected.chars().collect();
    if first != chars[..at].iter().collect::<String>()
        || second_text != chars[at..].iter().collect::<String>()
    {
        return Err(ParaRefusal::Unsupported("split-text-mismatch").into());
    }
    if super::para_atoms::atoms(p).unbalanced || super::para_atoms::atoms(&second).unbalanced {
        return Err(ParaRefusal::Unsupported("split-cut-a-field").into());
    }
    // The section mark belongs to the section's last paragraph (Word): the second half keeps
    // the original element with its `w:sectPr`, and the first half is the new paragraph,
    // inserted before it without one.
    let (new_el, before) = if sect {
        std::mem::swap(p, &mut second);
        let mut first_el = second;
        // The element's own attributes (paragraph ids) stay where it is.
        std::mem::swap(&mut p.attrs, &mut first_el.attrs);
        if let Some(ppr) = first_el.child_mut("pPr") {
            ppr.children
                .retain(|n| !matches!(n, Node::El(e) if e.local() == "sectPr"));
        }
        (first_el, true)
    } else {
        (second, false)
    };
    let last = *path.last().expect("path");
    let at_el = if before { last } else { last + 1 };
    if path.len() == 1 {
        doc.insert_block(at_el, new_el)?;
    } else {
        let block = doc.block_mut(path[0])?;
        let parent = at_mut(block, &path[1..path.len() - 1])?;
        let ci = el_index(parent, at_el).unwrap_or(parent.children.len());
        parent.children.insert(ci, Node::El(new_el));
    }
    let chars: Vec<char> = shown.chars().collect();
    Ok((
        path,
        chars[..shown_at].iter().collect(),
        chars[shown_at..].iter().collect(),
    ))
}

/// Merges body paragraph `index + 1` (read as `expected_next`) into paragraph `index` (read as
/// `expected`); see the module docs.
pub fn merge_paragraphs(
    input: &[u8],
    index: u32,
    expected: &str,
    expected_next: &str,
) -> Result<ParaMerged, ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    merge_in(&mut doc, index, expected, expected_next)?;
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!("joined paragraphs {} and {}", index + 1, index + 2),
    )?;
    edited.bytes = doc.save()?;
    Ok(ParaMerged {
        edited,
        text: format!("{expected}{expected_next}"),
        junction: expected.chars().count(),
    })
}

/// The merge of [`merge_paragraphs`] inside an open document.
pub(super) fn merge_in(
    doc: &mut Document,
    index: u32,
    expected: &str,
    expected_next: &str,
) -> Result<(), ParaError> {
    let (a, a_wrapped) = paragraph_path_tracked(doc, index)?;
    let (b, b_wrapped) = paragraph_path_tracked(doc, index + 1)?;
    let n = a.len();
    // Siblings only: two body blocks in a row or two paragraphs in a row of one cell.
    if b.len() != n || a[..n - 1] != b[..n - 1] || b[n - 1] != a[n - 1] + 1 {
        return Err(ParaRefusal::Unsupported("join-not-siblings").into());
    }
    let block = doc.block_mut(a[0])?;
    let p = at_mut(block, &a[1..])?;
    check_mark(p, a_wrapped)?;
    let p_view = View::of(p, expected)?;
    inspect_in(p, &p_view.text, Mode::Tracked)?;
    let p_sect = has_sect(p);
    let p_changed = props_changed(p);
    let inner_p = super::para_notes::fit_para(p, &p_view.text)?.inner_text(&p_view.text);
    let (inner_q, q_sect, q_changed) = {
        let q = if n == 1 {
            doc.block_mut(b[0])?
        } else {
            let block = doc.block_mut(a[0])?;
            let parent = at_mut(block, &a[1..n - 1])?;
            super::nth_el_mut(parent, b[n - 1]).ok_or("paragraph path")?
        };
        check_mark(q, b_wrapped)?;
        let view = View::of(q, expected_next)?;
        inspect_in(q, &view.text, Mode::Tracked)?;
        let fit = super::para_notes::fit_para(q, &view.text)?;
        (fit.inner_text(&view.text), has_sect(q), props_changed(q))
    };
    // The properties of one paragraph go with the join: a change recorded on them would go too.
    let dropped_changed = if p_sect && !q_sect {
        p_changed
    } else {
        q_changed
    };
    if dropped_changed {
        return Err(ParaRefusal::Tracked.into());
    }
    // The paragraph that goes: the next one, or, when either ends a section, the first (the
    // joined paragraph keeps the next one's section mark; with only the first one's, the two
    // sections become one).
    let gone_at = if q_sect || p_sect {
        a.clone()
    } else {
        b.clone()
    };
    let gone = if n == 1 {
        doc.remove_block(gone_at[0])?
    } else {
        let block = doc.block_mut(a[0])?;
        let parent = at_mut(block, &a[1..n - 1])?;
        let ci = el_index(parent, gone_at[n - 1]).ok_or("paragraph path")?;
        let Node::El(e) = parent.children.remove(ci) else {
            unreachable!("element index")
        };
        e
    };
    let block = doc.block_mut(a[0])?;
    let kept = at_mut(block, &a[1..])?;
    let not_ppr = |c: &Node| !matches!(c, Node::El(e) if e.local() == "pPr");
    if q_sect {
        // The first paragraph's properties with the next one's section mark, its runs first.
        let sect = kept
            .child("pPr")
            .and_then(|x| x.child("sectPr"))
            .cloned()
            .ok_or("section mark")?;
        let mut ppr = gone
            .child("pPr")
            .cloned()
            .unwrap_or_else(|| El::new("w:pPr"));
        ppr.children
            .retain(|n| !matches!(n, Node::El(e) if e.local() == "sectPr"));
        let at = ppr
            .children
            .iter()
            .position(|n| matches!(n, Node::El(e) if e.local() == "pPrChange"))
            .unwrap_or(ppr.children.len());
        ppr.children.insert(at, Node::El(sect));
        let rest: Vec<Node> = std::mem::take(&mut kept.children)
            .into_iter()
            .filter(not_ppr)
            .collect();
        kept.children.push(Node::El(ppr));
        kept.children
            .extend(gone.children.into_iter().filter(not_ppr));
        kept.children.extend(rest);
    } else if p_sect {
        // The next paragraph keeps its properties; the first one's runs go before its own.
        let at = usize::from(kept.child("pPr").is_some());
        let runs: Vec<Node> = gone.children.into_iter().filter(not_ppr).collect();
        kept.children.splice(at..at, runs);
    } else {
        kept.children
            .extend(gone.children.into_iter().filter(not_ppr));
    }
    if text_of(kept) != format!("{inner_p}{inner_q}") {
        return Err(ParaRefusal::Unsupported("join-text-mismatch").into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "para_split_tests.rs"]
mod tests;
