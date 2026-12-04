//! Footnote and endnote references in the light text edit (F-w-edit WE1): a reference is one
//! character of the runs' text ([`NOTE_CH`], [`super::text::item_chars`]), kept intact by
//! typing, Enter and joins and never cut or deleted.
//!
//! The page shows a reference as its label ("1", "iv", "†", nothing for a custom mark), so
//! the text the viewer sends holds the label where the runs hold one [`NOTE_CH`]. [`NoteFit`]
//! maps between the two: the viewer's text (outer) and the runs' text as the layout reads it
//! with one character per reference (inner). Every edit converts its offsets to the inner
//! text at its start and its texts back to the viewer's at its end.

use crate::verifier::xml::{El, Node};

use super::para_edit::ParaRefusal;
use super::para_pictures::PIC_CH;
use super::text::{at_path_mut, path_ref, segments, Seg};

/// The character a note reference stands for in the runs' text (never typed: the edit
/// refuses it in new text). U+FFF9, as U+FFFC is an inline picture's (`para_pictures`).
pub const NOTE_CH: char = '\u{FFF9}';

/// Longest label a reference may show (characters).
const MAX_LABEL: usize = 16;
/// Most references the fit aligns in one paragraph.
const MAX_NOTES: usize = 256;

/// Where each reference's label sits in the viewer's text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct NoteFit {
    /// Per reference, in order: its inner index and its label's outer range `[start, end)`.
    labels: Vec<(usize, usize, usize)>,
}

impl NoteFit {
    /// Aligns `outer` (the viewer's text) with `inner` (one [`NOTE_CH`] per reference): the
    /// text between references must match exactly, each label is up to [`MAX_LABEL`]
    /// characters without whitespace (a non-empty label is preferred; a reference the page
    /// does not show reads as an empty one). None when they do not match.
    pub fn of(inner: &str, outer: &str) -> Option<NoteFit> {
        let inner: Vec<char> = inner.chars().collect();
        let outer: Vec<char> = outer.chars().collect();
        let mut pieces: Vec<&[char]> = inner.split(|&c| c == NOTE_CH).collect();
        if pieces.len() == 1 {
            return (inner == outer).then(NoteFit::default);
        }
        if pieces.len() > MAX_NOTES + 1 {
            return None;
        }
        let first = pieces.remove(0);
        if !outer.starts_with(first) {
            return None;
        }
        let mut lens = Vec::with_capacity(pieces.len());
        let mut failed = std::collections::HashSet::new();
        if !fit(&pieces, &outer, 0, first.len(), &mut lens, &mut failed) {
            return None;
        }
        let mut labels = Vec::with_capacity(lens.len());
        let (mut i, mut o) = (first.len(), first.len());
        for (k, len) in lens.into_iter().enumerate() {
            labels.push((i, o, o + len));
            i += 1 + pieces[k].len();
            o += len + pieces[k].len();
        }
        Some(NoteFit { labels })
    }

    /// Whether the paragraph holds no reference.
    pub fn is_empty(&self) -> bool {
        self.labels.is_empty()
    }

    /// Inner boundary of outer boundary `o`: None strictly inside a label. At an empty
    /// label's place the boundary is before the reference (text typed there goes before it).
    pub fn inner(&self, o: usize) -> Option<usize> {
        let mut shift = 0isize;
        for &(_, s, e) in &self.labels {
            if s < o && o < e {
                return None;
            }
            if (s < e && e <= o) || (s == e && s < o) {
                shift += 1 - (e - s) as isize;
            }
        }
        Some((o as isize + shift) as usize)
    }

    /// Outer boundary of inner boundary `i` (right after a reference: after its label).
    pub fn outer(&self, i: usize) -> usize {
        let mut shift = 0isize;
        for &(k, s, e) in &self.labels {
            if k < i {
                shift += (e - s) as isize - 1;
            }
        }
        (i as isize + shift) as usize
    }

    /// The inner text of outer text `outer`, whose labels sit where this fit found them.
    pub fn inner_text(&self, outer: &str) -> String {
        let chars: Vec<char> = outer.chars().collect();
        let mut out = String::with_capacity(outer.len());
        let mut at = 0;
        for &(_, s, e) in &self.labels {
            out.extend(&chars[at.min(s)..s]);
            out.push(NOTE_CH);
            at = e;
        }
        out.extend(&chars[at.min(chars.len())..]);
        out
    }
}

fn fit(
    pieces: &[&[char]],
    outer: &[char],
    k: usize,
    pos: usize,
    lens: &mut Vec<usize>,
    failed: &mut std::collections::HashSet<(usize, usize)>,
) -> bool {
    if k == pieces.len() {
        return pos == outer.len();
    }
    if failed.contains(&(k, pos)) {
        return false;
    }
    let piece = pieces[k];
    let mut lengths: Vec<usize> = (1..=MAX_LABEL).collect();
    lengths.push(0);
    for len in lengths {
        let end = pos + len;
        if end + piece.len() > outer.len() {
            continue;
        }
        if outer[pos..end].iter().any(|c| c.is_whitespace()) {
            continue;
        }
        if outer[end..end + piece.len()] != *piece {
            continue;
        }
        lens.push(len);
        if fit(pieces, outer, k + 1, end + piece.len(), lens, failed) {
            return true;
        }
        lens.pop();
    }
    failed.insert((k, pos));
    false
}

/// The fit of paragraph `p` (its text as the layout reads it, one character per reference)
/// with the viewer's `expected`, refused as a mismatch when they do not align.
pub(super) fn fit_para(p: &El, expected: &str) -> Result<NoteFit, ParaRefusal> {
    let text = super::para_edit::LayoutText::of(p).text;
    NoteFit::of(&text, expected).ok_or(ParaRefusal::Unsupported("text-mismatch"))
}

/// Where an insertion of `text` at outer `a` (a == b of the edit's diff) goes when `a` falls
/// inside a label: at the label's start or end, whichever gives the same new text (a diff
/// cannot tell typing before a label "12" from typing inside it). The inner boundary.
pub(super) fn insertion_at(
    fit: &NoteFit,
    old: &str,
    new: &str,
    a: usize,
    text: &str,
) -> Result<usize, ParaRefusal> {
    if let Some(i) = fit.inner(a) {
        return Ok(i);
    }
    let chars: Vec<char> = old.chars().collect();
    for &(_, s, e) in &fit.labels {
        if !(s < a && a < e) {
            continue;
        }
        for at in [e, s] {
            let mut t: String = chars[..at].iter().collect();
            t.push_str(text);
            t.extend(&chars[at..]);
            if t == new {
                return inner_at(fit, at);
            }
        }
    }
    Err(ParaRefusal::Note)
}

/// [`super::owner_format::part`] of `span` in paragraph `p` as run-text layout offsets: the
/// span's ends in its first and last paragraph are the viewer's offsets, converted here (a
/// label cut by an end is taken whole).
pub(super) fn span_part(p: &El, span: &super::owner_format::Span, k: u32) -> (usize, usize, bool) {
    let text = super::para_edit::LayoutText::of(p).text;
    let len = text.chars().count();
    let fit = if k == span.from {
        NoteFit::of(&text, &span.from_text)
    } else if k == span.to {
        NoteFit::of(&text, &span.to_text)
    } else {
        None
    };
    let Some(fit) = fit.filter(|f| !f.is_empty()) else {
        return super::owner_format::part(span, k, len);
    };
    let (a, b, mark) = super::owner_format::part(span, k, fit.outer(len));
    let clamp = |o: usize, up: bool| {
        fit.inner(o).unwrap_or_else(|| {
            let (s, e) = fit
                .labels
                .iter()
                .find(|l| l.1 < o && o < l.2)
                .map_or((o, o), |l| (l.1, l.2));
            fit.inner(if up { e } else { s }).unwrap_or(0)
        })
    };
    (clamp(a, false), clamp(b, true), mark)
}

/// A paragraph's text read back from the file without the viewer's (an undo restoring it,
/// the paragraph after a removed break): its note references left out, as their labels are
/// not known here; the viewer's next layout reads them.
pub(super) fn shown(inner: &str) -> String {
    inner.chars().filter(|&c| c != NOTE_CH).collect()
}

/// Inner offset of outer offset `o`, refused inside a label.
pub(super) fn inner_at(fit: &NoteFit, o: usize) -> Result<usize, ParaRefusal> {
    fit.inner(o).ok_or(ParaRefusal::Note)
}

/// The run item holding note reference character `k` of the runs' text.
fn note_seg(segs: &[Seg], p: &El, k: usize) -> Option<Seg> {
    let s = segs
        .iter()
        .find(|s| s.start == k && s.len == 1 && !s.is_text)?;
    let Some(Node::El(r)) = path_ref(p, &s.path).children.get(s.run) else {
        return None;
    };
    let Some(Node::El(x)) = r.children.get(s.item) else {
        return None;
    };
    is_note(x).then(|| s.clone())
}

/// Whether run-text character `k` of `p` is a note reference.
pub(super) fn is_note_at(p: &El, segs: &[Seg], k: usize) -> bool {
    note_seg(segs, p, k).is_some()
}

/// Whether run item `x` is a note reference or a note's own mark.
pub(super) fn is_note(x: &El) -> bool {
    matches!(
        x.local(),
        "footnoteReference" | "endnoteReference" | "footnoteRef" | "endnoteRef"
    )
}

/// A run's properties for text typed next to a note reference: the reference's own look
/// (superscript, its character style) is not carried over.
pub(super) fn plain(mut rpr: El) -> Option<El> {
    rpr.children.retain(|n| {
        !matches!(n, Node::El(e) if matches!(e.local(), "vertAlign" | "rStyle" | "position"
            | "ins" | "del" | "moveFrom" | "moveTo" | "rPrChange"))
    });
    let keep = rpr.els().next().is_some();
    keep.then_some(rpr)
}

/// Properties for text typed at run-text index `r` next to the reference at `k`: those of
/// the text on the other side of `r` when it is text, else the reference's without its look.
fn typing_rpr(p: &El, segs: &[Seg], chars: &[char], k: usize, r: usize) -> Option<El> {
    let other = if r > k { Some(r) } else { k.checked_sub(1) };
    let text_at = |o: usize| chars.get(o).is_some_and(|&c| c != NOTE_CH && c != PIC_CH);
    if let Some(o) = other.filter(|&o| text_at(o)) {
        if let Some(x) = super::para_atoms::rpr_at(p, segs, o) {
            return plain(x);
        }
        return None;
    }
    super::para_atoms::rpr_at(p, segs, k).and_then(plain)
}

/// Inserts `text` at run-text index `r` when the ordinary insertion would put it inside a
/// note reference's or an inline picture's run (right after one, or before one at the
/// paragraph's start): the reference or picture gets a run of its own, its XML unchanged, and
/// the text a run beside it. None when `r` is not such a place.
pub(super) fn insert_at_note(p: &mut El, r: usize, text: &str) -> Option<bool> {
    let (chars, segs) = segments(p);
    let atom = |c: Option<&char>| matches!(c, Some(&NOTE_CH) | Some(&PIC_CH));
    let k = if r > 0 && atom(chars.get(r - 1)) {
        r - 1
    } else if r == 0 && atom(chars.first()) {
        0
    } else {
        return None;
    };
    let seg = note_seg(&segs, p, k).or_else(|| super::para_pictures::pic_seg(&segs, p, k))?;
    let rpr = typing_rpr(p, &segs, &chars, k, r);
    let container = at_path_mut(p, &seg.path);
    // The reference alone in its run: split before it, then after it.
    let run = if super::replace::split_run(container, seg.run, seg.item, 0) {
        seg.run + 1
    } else {
        seg.run
    };
    let item = match &container.children[run] {
        Node::El(x) => x.children.iter().position(
            |n| matches!(n, Node::El(e) if is_note(e) || super::para_pictures::counts(e)),
        )?,
        _ => return Some(false),
    };
    super::replace::split_run(container, run, item + 1, 0);
    let at = if r > k { run + 1 } else { run };
    container
        .children
        .insert(at, Node::El(super::text::text_run(rpr.as_ref(), text)));
    Some(true)
}

#[cfg(test)]
#[path = "para_notes_tests.rs"]
mod tests;
