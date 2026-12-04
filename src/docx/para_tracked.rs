//! Owner edits in paragraphs that hold tracked changes (WT1 of M122). The edit is plain (never
//! tracked) and every revision stays as it is, still to be accepted or rejected:
//!
//! - A recorded format change (`w:rPrChange`, `w:pPrChange`) stays on its run or paragraph; a
//!   run cut by an edit keeps it on both halves. Formatting such a run, or such a paragraph,
//!   is refused ([`ParaRefusal::Tracked`]): it would rewrite the recorded old formatting.
//! - Text typed at the edge of a tracked insertion or move (`w:ins`, `w:moveTo`) goes outside
//!   it ([`super::para_atoms`]). Text typed inside one joins it and Backspace removes its
//!   characters, as Word does with track changes off (WTC1); removing its whole text removes
//!   the insertion. An edit across its edge is refused ([`ParaRefusal::TrackedInside`]).
//! - A deletion (`w:del`, `w:moveFrom`) is not text in the final view: an edit whose range
//!   holds one is refused, text typed beside one never goes into it. In the markup view the
//!   viewer's text holds the deleted text ([`View`]): the edit is mapped onto the final view,
//!   and refused when it touches deleted text.
//! - A tracked paragraph mark (`w:pPr/w:rPr/w:ins|w:del`) or a paragraph inside a tracked
//!   insertion wrapper refuses Enter and joins ([`ParaRefusal::Tracked`]); text edits in it
//!   follow the rules above.

use crate::verifier::xml::{El, Node};

use super::para_atoms::{Anchor, Atoms};
use super::para_edit::{text_diff, LayoutText, ParaInfo, ParaRefusal};
use super::para_notes::NoteFit;
use super::text::segments;

/// Marks a deletion revealed as text in the markup copy of a paragraph.
const REVEALED: &str = "amba-revealed";

/// Whether an edit of run-text range `[s, e)` (an insertion when `s == e`) may go ahead: it
/// holds no tracked deletion and never crosses the edge of a tracked insertion or move. An
/// edit inside one stays in it, as Word does with track changes off (WTC1): typed text joins
/// the insertion and Backspace removes its characters.
pub(super) fn check_range(atoms: &Atoms, s: usize, e: usize) -> Result<(), ParaRefusal> {
    let crosses = s < e
        && (atoms
            .revisions
            .iter()
            .any(|r| s < r.end && e > r.start && !(r.start <= s && e <= r.end))
            || atoms.deletions.iter().any(|&(d, _)| s < d && d < e));
    if crosses {
        Err(ParaRefusal::TrackedInside)
    } else {
        Ok(())
    }
}

/// The tracked insertions whose whole text is run-text range `[s, e)`: removing that text
/// removes them too ([`drop_emptied`]).
pub(super) fn whole_revisions(atoms: &Atoms, s: usize, e: usize) -> Vec<Anchor> {
    atoms
        .revisions
        .iter()
        .filter(|r| s < e && r.start == s && r.end == e)
        .map(|r| r.first.clone())
        .collect()
}

/// After the whole text of tracked insertion `at` was removed: the insertion goes too when
/// only empty runs are left in it, as Word does. A move keeps its element (its range marks
/// pair with the moved-from side).
pub(super) fn drop_emptied(p: &mut El, at: &Anchor) {
    let parent = super::text::at_path_mut(p, &at.path);
    let empty = matches!(
        parent.children.get(at.index),
        Some(Node::El(x)) if x.local() == "ins"
            && x.els().all(|r| r.local() == "r" && r.els().all(|i| i.local() == "rPr"))
    );
    if empty {
        parent.children.remove(at.index);
    }
}

/// Which side of deleted text an insertion or a split goes to (the markup view shows it).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Side {
    Before,
    After,
}

/// The element edge for an insertion or a split at run-text index `r` on `side` of the
/// deletions there: before the first, or after the last (`true`: after the element).
pub(super) fn deletion_edge(atoms: &Atoms, r: usize, side: Side) -> Option<(Anchor, bool)> {
    let mut at = atoms.deletions.iter().filter(|(d, _)| *d == r);
    match side {
        Side::Before => at.next().map(|(_, a)| (a.clone(), false)),
        Side::After => at.next_back().map(|(_, a)| (a.clone(), true)),
    }
}

/// The paragraph mark is a tracked insertion, deletion or move.
pub(super) fn tracked_mark(p: &El) -> bool {
    p.child("pPr")
        .and_then(|x| x.child("rPr"))
        .is_some_and(|r| {
            r.els()
                .any(|x| matches!(x.local(), "ins" | "del" | "moveFrom" | "moveTo"))
        })
}

/// The paragraph's properties hold a recorded change (`w:pPrChange`).
pub(super) fn props_changed(p: &El) -> bool {
    p.child("pPr")
        .is_some_and(|x| x.child("pPrChange").is_some())
}

/// Enter or a join at this paragraph: refused when its mark is tracked or a tracked insertion
/// wrapper holds it (`wrapped`).
pub(super) fn check_mark(p: &El, wrapped: bool) -> Result<(), ParaRefusal> {
    if wrapped || tracked_mark(p) {
        Err(ParaRefusal::Tracked)
    } else {
        Ok(())
    }
}

/// Whether a run in run-text range `[s, e)` (the run at `s` when `s == e`) records a format
/// change.
pub(super) fn format_changed(p: &El, s: usize, e: usize) -> bool {
    let (_, segs) = segments(p);
    segs.iter()
        .filter(|g| {
            if s == e {
                g.start <= s && s < g.start + g.len.max(1)
            } else {
                g.start < e && g.start + g.len > s
            }
        })
        .any(|g| {
            matches!(
                super::text::path_ref(p, &g.path).children.get(g.run),
                Some(Node::El(r)) if r.child("rPr").is_some_and(|x| x.child("rPrChange").is_some())
            )
        })
}

/// Formatting run-text range `[s, e)` of `p` (`run`), its mark (`mark`) and its properties
/// (`para`): refused inside a tracked insertion or move, and where it would rewrite a
/// recorded format change. A deletion in the range is left as it is.
pub(super) fn check_format(
    p: &El,
    (s, e): (usize, usize),
    run: bool,
    mark: bool,
    para: bool,
) -> Result<(), ParaRefusal> {
    if run && s < e {
        let atoms = super::para_atoms::atoms(p);
        if atoms.revisions.iter().any(|r| s < r.end && e > r.start) {
            return Err(ParaRefusal::TrackedInside);
        }
        if format_changed(p, s, e) {
            return Err(ParaRefusal::Tracked);
        }
    }
    let mark_changed = || {
        p.child("pPr")
            .and_then(|x| x.child("rPr"))
            .is_some_and(|r| r.child("rPrChange").is_some())
    };
    if (run && mark && mark_changed()) || (para && props_changed(p)) {
        return Err(ParaRefusal::Tracked);
    }
    Ok(())
}

/// A selection's span in the final view of its end paragraphs (`first`, `last`: the
/// paragraphs as read, the same one for a selection in one paragraph); refused when either
/// end range holds deleted text of the markup view.
pub(super) fn final_span(
    span: &super::owner_format::Span,
    first: &El,
    last: &El,
) -> Result<super::owner_format::Span, ParaRefusal> {
    let mut out = span.clone();
    let from = View::of(first, &span.from_text)?;
    let from_end = if span.from == span.to {
        span.to_offset
    } else {
        span.from_text.chars().count()
    };
    let (a, _) = from.range(span.from_offset, from_end.max(span.from_offset))?;
    let to = View::of(last, &span.to_text)?;
    let to_start = if span.from == span.to {
        span.from_offset.min(span.to_offset)
    } else {
        0
    };
    let (_, b) = to.range(to_start, span.to_offset.max(to_start))?;
    out.from_offset = a;
    out.from_text = from.text;
    out.to_offset = b;
    out.to_text = to.text;
    Ok(out)
}

/// How the viewer read a paragraph: in the final view (deleted text not shown) or in the
/// markup view, where its text holds the deleted text.
pub(super) struct View {
    /// The paragraph's text in the final view.
    pub text: String,
    /// The deleted text as character ranges of the viewer's text (none in the final view).
    deleted: Vec<(usize, usize)>,
}

impl View {
    /// The view of paragraph `p` that the viewer's text `shown` matches.
    pub fn of(p: &El, shown: &str) -> Result<View, ParaRefusal> {
        let plain = View {
            text: shown.to_string(),
            deleted: Vec::new(),
        };
        if !has_deletion(p) || NoteFit::of(&LayoutText::of(p).text, shown).is_some() {
            return Ok(plain);
        }
        // Neither view: the paragraph check refuses the mismatch as it always has.
        let Some(deleted) = markup_deleted(p, shown) else {
            return Ok(plain);
        };
        let text = shown
            .chars()
            .enumerate()
            .filter(|(i, _)| !in_ranges(&deleted, *i))
            .map(|(_, c)| c)
            .collect();
        Ok(View { text, deleted })
    }

    fn inside(&self, o: usize) -> bool {
        self.deleted.iter().any(|&(s, e)| s < o && o < e)
    }

    /// The final-view text of an edit from `shown` to `new` (both in this view). Refused when
    /// it changes deleted text; an insertion inside deleted text moves to its edge when the
    /// result is the same text (typing "a" before a deleted "a").
    /// An insertion at the edge of deleted text also returns its final-view offset and the
    /// side it goes to.
    pub fn edit(
        &self,
        shown: &str,
        new: &str,
    ) -> Result<(String, Option<(usize, Side)>), ParaRefusal> {
        if self.deleted.is_empty() {
            return Ok((new.to_string(), None));
        }
        let old: Vec<char> = shown.chars().collect();
        let (a, b, text) = text_diff(shown, new);
        let len = b - a;
        let mut t: Vec<char> = text.chars().collect();
        let a = if a < b {
            if self.deleted.iter().any(|&(s, e)| a < e && b > s) {
                return Err(ParaRefusal::TrackedInside);
            }
            a
        } else {
            self.slide(&old, a, &mut t)
                .ok_or(ParaRefusal::TrackedInside)?
        };
        let b = a + len;
        let keep = |r: std::ops::Range<usize>| -> String {
            r.filter(|&i| !in_ranges(&self.deleted, i))
                .map(|i| old[i])
                .collect()
        };
        let hint = if len == 0 {
            self.side_at(a).map(|side| (self.outer_inner(a), side))
        } else {
            None
        };
        let t: String = t.into_iter().collect();
        Ok((format!("{}{t}{}", keep(0..a), keep(b..old.len())), hint))
    }

    /// The nearest place for inserting `t` at `a` of `old` that is not inside deleted text
    /// and gives the same result (`t` rotated as it moves).
    fn slide(&self, old: &[char], a: usize, t: &mut Vec<char>) -> Option<usize> {
        if !self.inside(a) || t.is_empty() {
            return Some(a);
        }
        let (mut l, mut lt) = (a, t.clone());
        let (mut r, mut rt) = (a, t.clone());
        loop {
            let left = l > 0 && old[l - 1] == *lt.last()?;
            if left {
                lt.rotate_right(1);
                l -= 1;
                if !self.inside(l) {
                    *t = lt;
                    return Some(l);
                }
            }
            let right = r < old.len() && old[r] == rt[0];
            if right {
                rt.rotate_left(1);
                r += 1;
                if !self.inside(r) {
                    *t = rt;
                    return Some(r);
                }
            }
            if !left && !right {
                return None;
            }
        }
    }

    /// Which side of deleted text offset `o` of the viewer's text is on, when it is at one's
    /// edge.
    pub fn side_at(&self, o: usize) -> Option<Side> {
        if self.deleted.iter().any(|&(s, _)| s == o) {
            Some(Side::Before)
        } else if self.deleted.iter().any(|&(_, e)| e == o) {
            Some(Side::After)
        } else {
            None
        }
    }

    /// [`View::inner`] of an offset known to be outside deleted text.
    fn outer_inner(&self, o: usize) -> usize {
        self.inner(o).unwrap_or(o)
    }

    /// Character offset `o` of the viewer's text in the final view; refused inside deleted
    /// text.
    pub fn inner(&self, o: usize) -> Result<usize, ParaRefusal> {
        if self.inside(o) {
            return Err(ParaRefusal::TrackedInside);
        }
        let before: usize = self
            .deleted
            .iter()
            .map(|&(s, e)| e.min(o).saturating_sub(s))
            .sum();
        Ok(o - before)
    }

    /// Range `[a, b)` of the viewer's text in the final view; refused when it holds deleted
    /// text.
    pub fn range(&self, a: usize, b: usize) -> Result<(usize, usize), ParaRefusal> {
        if a < b && self.deleted.iter().any(|&(s, e)| a < e && b > s) {
            return Err(ParaRefusal::TrackedInside);
        }
        Ok((self.inner(a)?, self.inner(b)?))
    }

    /// Final-view offset `f` in the viewer's text (before deleted text at the same place).
    fn outer(&self, f: usize) -> usize {
        let mut shift = 0;
        for &(s, e) in &self.deleted {
            if s - shift < f {
                shift += e - s;
            } else {
                break;
            }
        }
        f + shift
    }

    /// A paragraph check made on the final view, in the viewer's offsets and text.
    pub fn shown(&self, info: ParaInfo, shown: &str) -> ParaInfo {
        let pair = |v: Vec<(usize, usize)>| -> Vec<(usize, usize)> {
            v.into_iter()
                .map(|(s, e)| (self.outer(s), self.outer(e)))
                .collect()
        };
        ParaInfo {
            text: shown.to_string(),
            links: pair(info.links),
            breaks: info.breaks.into_iter().map(|b| self.outer(b)).collect(),
            fields: pair(info.fields),
        }
    }
}

fn in_ranges(ranges: &[(usize, usize)], i: usize) -> bool {
    ranges.iter().any(|&(s, e)| s <= i && i < e)
}

/// Whether `p` holds deleted content (a tracked paragraph mark's empty `w:del` is none).
fn has_deletion(p: &El) -> bool {
    let mut hit = false;
    p.walk(&mut |x| hit |= matches!(x.local(), "del" | "moveFrom") && x.els().next().is_some());
    hit
}

/// The deleted text of `p` as character ranges of `shown`, when `shown` is its markup view.
fn markup_deleted(p: &El, shown: &str) -> Option<Vec<(usize, usize)>> {
    let mut q = p.clone();
    reveal(&mut q, false);
    let lt = LayoutText::of(&q);
    let fit = NoteFit::of(&lt.text, shown)?;
    let (_, segs) = segments(&q);
    let gone: Vec<usize> = segs
        .iter()
        .filter(|g| revealed(&q, &g.path))
        .flat_map(|g| g.start..g.start + g.len)
        .collect();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for i in 0..lt.text.chars().count() {
        if !lt.char_at(i).is_some_and(|r| gone.contains(&r)) {
            continue;
        }
        let (a, b) = (fit.outer(i), fit.outer(i + 1));
        match out.last_mut() {
            Some(last) if last.1 == a => last.1 = b,
            _ => out.push((a, b)),
        }
    }
    Some(out)
}

/// Turns the deletions of `e` into text the layout reader reads (the markup view's text).
fn reveal(e: &mut El, deleted: bool) {
    for n in e.children.iter_mut() {
        let Node::El(c) = n else { continue };
        match c.local() {
            "del" | "moveFrom" if !deleted => {
                c.name = "w:ins".into();
                c.attrs.push((REVEALED.into(), "1".into()));
                reveal(c, true);
            }
            "delText" if deleted => c.name = "w:t".into(),
            "delInstrText" if deleted => c.name = "w:instrText".into(),
            // A tracked paragraph mark is no text.
            "pPr" | "rPr" => {}
            _ => reveal(c, deleted),
        }
    }
}

/// Whether the container path from `q` passes a revealed deletion.
fn revealed(q: &El, path: &[usize]) -> bool {
    let mut cur = q;
    for &i in path {
        let Some(Node::El(c)) = cur.children.get(i) else {
            return false;
        };
        if c.attrs.iter().any(|(k, _)| k == REVEALED) {
            return true;
        }
        cur = c;
    }
    false
}

#[cfg(test)]
#[path = "para_tracked_tests.rs"]
pub(crate) mod tests;
