//! Deleting across paragraph marks and breaks in the Word page view.
//!
//! [`delete_break`]: a page or column break (`w:br w:type="page|column"`) the layout reads as
//! no text is removed at its place in the paragraph; a paragraph that held nothing but the
//! break can be removed with it (`drop`), so the paragraph after it keeps its own properties.
//!
//! [`delete_range`]: a selection from a character of one paragraph to a character of a later
//! one is removed and the two boundary paragraphs are joined: the first keeps its properties,
//! the remaining text keeps its runs. Both must be siblings (body paragraphs, or paragraphs of
//! one table cell); whole tables between body paragraphs go with the selection. Bookmarks and
//! comment ranges of the removed part are kept at the junction so their pairs stay whole.
//! Refused, with nothing changed, as the light text edit ([`super::para_edit`]): fields,
//! note references, content controls, hyperlinks, objects, comment references and section
//! breaks in what is removed, or a table crossed partly. [`check_range`] runs the same rules
//! without writing.
//!
//! Tracked changes outside what is removed stay as they are (WT2, as in `para_tracked`):
//! inserted, deleted or moved text in the range, or a break inside one, is refused
//! ([`ParaRefusal::TrackedInside`]); so are a tracked paragraph mark, an insertion wrapper and
//! a recorded paragraph change that would go ([`ParaRefusal::Tracked`]). Deleted text at an
//! end of the range stays on the kept side.
//!
//! [`restore_paragraphs`] undoes either: the paragraph the edit left is replaced by the
//! paragraphs (and tables between them) of the file as it was before the edit (its revision
//! snapshot), so the undo restores every property and run exactly.

use crate::verifier::xml::{El, Node};

use super::para_content::{tracked_props, Mode};
use super::para_edit::{
    boundaries, inspect_in, paragraph_path_tracked, LayoutText, ParaError, ParaRefusal, MARKERS,
};
use super::para_notes::NOTE_CH;
use super::para_pictures::PIC_CH;
use super::para_split::{at_mut, cut_index, done, has_sect};
use super::para_tracked::{check_mark, props_changed, tracked_mark, View};
use super::text::at_path_mut;
use super::{nth_el, Document};
use crate::edit_docx::DocEdited;
use crate::opc::el_index;

/// A removed break: the package, whether its paragraph went too, and the text of the
/// paragraph now at the index (the next one when it went).
pub struct BreakDeleted {
    pub edited: DocEdited,
    pub dropped: bool,
    pub text: String,
}

/// A removed range: the package, the joined paragraph's text and where the junction is.
pub struct RangeDeleted {
    pub edited: DocEdited,
    pub text: String,
    pub junction: usize,
}

/// Paragraphs put back from a snapshot: the package and the first one's text.
pub struct Restored {
    pub edited: DocEdited,
    pub text: String,
}

/// Paragraph `path` below body block `path[0]`, read only.
fn at_ref<'a>(block: &'a El, path: &[usize]) -> Result<&'a El, ParaError> {
    path.iter()
        .try_fold(block, |e, &i| nth_el(e, i))
        .ok_or_else(|| "paragraph path".into())
}

/// Removes the break at run-text index `k` (and its run when nothing else is left in it).
fn remove_break(p: &mut El, k: usize) -> Result<(), ParaRefusal> {
    let seg = super::text::segments(p)
        .1
        .into_iter()
        .find(|s| s.start == k && !s.is_text && s.len == 1)
        .ok_or(ParaRefusal::Unsupported("break-not-found"))?;
    if in_revision(p, &seg.path) {
        return Err(ParaRefusal::TrackedInside);
    }
    let parent = at_path_mut(p, &seg.path);
    let Some(Node::El(run)) = parent.children.get_mut(seg.run) else {
        return Err(ParaRefusal::Unsupported("break-run-missing"));
    };
    run.children.remove(seg.item);
    if run
        .els()
        .all(|e| matches!(e.local(), "rPr" | "lastRenderedPageBreak"))
    {
        parent.children.remove(seg.run);
    }
    Ok(())
}

/// Whether the container path from `p` passes a tracked insertion, deletion or move.
fn in_revision(p: &El, path: &[usize]) -> bool {
    let mut cur = p;
    for &i in path {
        let Some(Node::El(c)) = cur.children.get(i) else {
            return false;
        };
        if is_revision(c) {
            return true;
        }
        cur = c;
    }
    false
}

fn is_revision(e: &El) -> bool {
    matches!(e.local(), "ins" | "del" | "moveFrom" | "moveTo")
}

/// A break the final view does not read: one inside a deletion.
fn deleted_break(p: &El) -> bool {
    let mut hit = false;
    p.walk(&mut |x| {
        if matches!(x.local(), "del" | "moveFrom") {
            x.walk(&mut |y| hit |= y.local() == "br");
        }
    });
    hit
}

/// A paragraph with no content left but its properties and empty runs.
fn empty(p: &El) -> bool {
    p.els().all(|e| match e.local() {
        "pPr" | "proofErr" => true,
        "r" => e
            .els()
            .all(|x| matches!(x.local(), "rPr" | "lastRenderedPageBreak")),
        _ => false,
    })
}

/// Removes the page or column break at character boundary `at` of body paragraph `index`
/// (read as `expected`). With `drop`, the paragraph, which must then be empty and followed by
/// a paragraph in the same container, is removed too.
pub fn delete_break(
    input: &[u8],
    index: u32,
    expected: &str,
    at: usize,
    drop: bool,
) -> Result<BreakDeleted, ParaError> {
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let text = break_edit(&mut doc, index, expected, at, drop)?;
    let what = if drop {
        "removed the break paragraph"
    } else {
        "removed a break in paragraph"
    };
    let mut edited = done(&mut doc, blocks_before, format!("{what} {}", index + 1))?;
    edited.bytes = doc.save()?;
    Ok(BreakDeleted {
        edited,
        dropped: drop,
        text,
    })
}

/// [`delete_break`] on an open document; the text of the paragraph now at `index`.
pub(super) fn break_edit(
    doc: &mut Document,
    index: u32,
    expected: &str,
    at: usize,
    drop: bool,
) -> Result<String, ParaError> {
    let (path, wrapped) = paragraph_path_tracked(doc, index)?;
    let n = path.len();
    let block = doc.block_mut(path[0])?;
    let p = at_mut(block, &path[1..])?;
    // In the markup view the text holds deleted text: the break is found in the final view.
    let view = View::of(p, expected)?;
    inspect_in(p, &view.text, Mode::Tracked)?;
    // The paragraph going with its break would take its revisions along.
    if drop && (wrapped || tracked_props(p)) {
        return Err(ParaRefusal::Tracked.into());
    }
    let fit = super::para_notes::fit_para(p, &view.text)?;
    let k = match LayoutText::of(p).break_at(super::para_notes::inner_at(&fit, view.inner(at)?)?) {
        Some(k) => k,
        None if deleted_break(p) => return Err(ParaRefusal::TrackedInside.into()),
        None => return Err(ParaRefusal::Unsupported("break-not-at-offset").into()),
    };
    remove_break(p, k)?;
    if LayoutText::of(p).text != fit.inner_text(&view.text) {
        return Err(ParaRefusal::Unsupported("break-text-mismatch").into());
    }
    if drop {
        if !empty(p) || has_sect(p) {
            return Err(ParaRefusal::Unsupported("break-drop-not-empty").into());
        }
        if n == 1 {
            let next =
                doc.content_blocks()? > path[0] + 1 && doc.block(path[0] + 1)?.local() == "p";
            if !next {
                return Err(ParaRefusal::Unsupported("break-drop-no-next").into());
            }
            doc.remove_block(path[0])?;
            let next = LayoutText::of(doc.block(path[0])?).text;
            Ok(super::para_notes::shown(&next))
        } else {
            let block = doc.block_mut(path[0])?;
            let parent = at_mut(block, &path[1..n - 1])?;
            let last = path[n - 1];
            let next = nth_el(parent, last + 1)
                .filter(|e| e.local() == "p")
                .map(LayoutText::of);
            let Some(next) = next else {
                return Err(ParaRefusal::Unsupported("break-drop-no-next").into());
            };
            let ci = el_index(parent, last).ok_or("paragraph path")?;
            parent.children.remove(ci);
            Ok(super::para_notes::shown(&next.text))
        }
    } else {
        Ok(expected.to_string())
    }
}

/// Whether what stands between paragraphs `from` and `to` may go with a range that reaches from one
/// to the other, as [`delete_range`] tells it.
pub(super) fn check_between(doc: &mut Document, from: u32, to: u32) -> Result<(), ParaError> {
    let (a, _) = paragraph_path_tracked(doc, from)?;
    let (b, _) = paragraph_path_tracked(doc, to)?;
    let n = a.len();
    if b.len() != n || a[..n - 1] != b[..n - 1] || b[n - 1] <= a[n - 1] {
        return Err(ParaRefusal::Unsupported("range-not-siblings").into());
    }
    for i in a[n - 1] + 1..b[n - 1] {
        if n == 1 {
            scan_removed(doc.block(i)?)?;
        } else {
            let parent = at_ref(doc.block(a[0])?, &a[1..n - 1])?;
            scan_removed(nth_el(parent, i).ok_or("paragraph path")?)?;
        }
    }
    Ok(())
}

/// Why content removed with a range may not go: what the light editor never deletes. In a
/// paragraph whose mark and properties are plain, revised text is refused as inside a
/// revision and a recorded run format change goes with its text.
fn scan_removed(e: &El) -> Result<(), ParaRefusal> {
    let para = e.local() == "p";
    if para && (tracked_mark(e) || props_changed(e)) {
        return Err(ParaRefusal::Tracked);
    }
    let mut found: Option<ParaRefusal> = None;
    e.walk(&mut |x| {
        let r = match x.local() {
            "fldChar" | "instrText" | "delInstrText" | "fldSimple" => ParaRefusal::Field,
            "footnoteReference" | "endnoteReference" => ParaRefusal::Note,
            "ins" | "del" | "moveFrom" | "moveTo" | "delText" if para => ParaRefusal::TrackedInside,
            "rPrChange" if para => return,
            "ins" | "del" | "moveFrom" | "moveTo" | "delText" | "rPrChange" | "pPrChange"
            | "tblPrChange" | "trPrChange" | "tcPrChange" | "sectPrChange" | "cellIns"
            | "cellDel" | "cellMerge" | "numberingChange" | "moveFromRangeStart"
            | "moveToRangeStart" => ParaRefusal::Tracked,
            "sdt" => ParaRefusal::Control,
            "drawing" | "pict" | "object" | "AlternateContent" => ParaRefusal::Object,
            "hyperlink" => ParaRefusal::Link,
            "sectPr" => ParaRefusal::Section,
            "commentReference" => ParaRefusal::Unsupported("range-removes-comment"),
            "customXml" => ParaRefusal::Unsupported("range-removes-custom-xml"),
            "altChunk" => ParaRefusal::Unsupported("range-removes-alt-chunk"),
            "oMath" | "oMathPara" => ParaRefusal::Unsupported("range-removes-math"),
            _ => return,
        };
        found.get_or_insert(r);
    });
    found.map_or(Ok(()), Err)
}

/// A node at a range's end that stays on the kept side: deleted text, a marker or white space.
fn stays(n: &Node) -> bool {
    match n {
        Node::El(e) => matches!(e.local(), "del" | "moveFrom") || MARKERS.contains(&e.local()),
        _ => true,
    }
}

/// Whether removed content holds tracked text or a move range.
fn revised(n: &Node) -> bool {
    let mut hit = false;
    if let Node::El(e) = n {
        e.walk(&mut |x| {
            hit |= is_revision(x)
                || matches!(
                    x.local(),
                    "delText" | "moveFromRangeStart" | "moveToRangeStart"
                )
        });
    }
    hit
}

/// Bookmark and comment range markers in `nodes`, at any depth (their pairs stay whole).
fn markers(nodes: &[Node], out: &mut Vec<Node>) {
    for n in nodes {
        if let Node::El(e) = n {
            marker_els(e, out);
        }
    }
}

fn marker_els(e: &El, out: &mut Vec<Node>) {
    if MARKERS.contains(&e.local()) && e.local() != "proofErr" {
        out.push(Node::El(e.clone()));
    } else {
        markers(&e.children, out);
    }
}

/// The removal itself (see the module docs): the document with the joined paragraph, the
/// body blocks before, and the joined text.
#[allow(clippy::too_many_arguments)]
pub(super) fn range_edit(
    input: &[u8],
    from: u32,
    from_text: &str,
    from_off: usize,
    to: u32,
    to_text: &str,
    to_off: usize,
) -> Result<(Document, usize, String), ParaError> {
    if to <= from
        || !boundaries(from_text).contains(&from_off)
        || !boundaries(to_text).contains(&to_off)
    {
        return Err(ParaRefusal::BadText.into());
    }
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let (a, a_wrapped) = paragraph_path_tracked(&mut doc, from)?;
    let (b, b_wrapped) = paragraph_path_tracked(&mut doc, to)?;
    let n = a.len();
    // Siblings only: a selection out of or into a table, or across cells, is refused.
    if b.len() != n || a[..n - 1] != b[..n - 1] || b[n - 1] <= a[n - 1] {
        return Err(ParaRefusal::Unsupported("range-not-siblings").into());
    }
    let (first, last) = (a[n - 1], b[n - 1]);
    let (from_in, inner_from) = {
        let block = doc.block(a[0])?;
        let parent = if n == 1 {
            None
        } else {
            Some(at_ref(block, &a[1..n - 1])?)
        };
        let p = at_ref(block, &a[1..])?;
        // Its mark goes with the range; in the markup view the removed part holds no deleted text.
        check_mark(p, a_wrapped)?;
        let view = View::of(p, from_text)?;
        let (from_off, _) = view.range(from_off, from_text.chars().count())?;
        let from_text = view.text.as_str();
        let info = inspect_in(p, from_text, Mode::Tracked)?;
        if has_sect(p) {
            return Err(ParaRefusal::Section.into());
        }
        if info.fields.iter().any(|&(_, fe)| fe > from_off) {
            return Err(ParaRefusal::Field.into());
        }
        if info.links.iter().any(|&(_, he)| he > from_off) {
            return Err(ParaRefusal::Link.into());
        }
        if let Some(parent) = parent {
            for i in first + 1..last {
                scan_removed(nth_el(parent, i).ok_or("paragraph path")?)?;
            }
        }
        let fit = super::para_notes::fit_para(p, from_text)?;
        let at = super::para_notes::inner_at(&fit, from_off)?;
        let inner = fit.inner_text(from_text);
        if inner.chars().skip(at).any(|c| c == NOTE_CH) {
            return Err(ParaRefusal::Note.into());
        }
        // A picture goes with its own Backspace or Delete, not with a range across paragraphs.
        if inner.chars().skip(at).any(|c| c == PIC_CH) {
            return Err(ParaRefusal::Object.into());
        }
        (at, inner)
    };
    if n == 1 {
        for i in first + 1..last {
            scan_removed(doc.block(i)?)?;
        }
    }
    let q = at_ref(doc.block(b[0])?, &b[1..])?;
    // Its properties go with the range: a change recorded on them would go too.
    check_mark(q, b_wrapped)?;
    if props_changed(q) {
        return Err(ParaRefusal::Tracked.into());
    }
    let view = View::of(q, to_text)?;
    let (_, to_f) = view.range(0, to_off)?;
    let info = inspect_in(q, &view.text, Mode::Tracked)?;
    if has_sect(q) {
        return Err(ParaRefusal::Section.into());
    }
    if info.fields.iter().any(|&(fs, _)| fs < to_f) {
        return Err(ParaRefusal::Field.into());
    }
    if info.links.iter().any(|&(hs, _)| hs < to_f) {
        return Err(ParaRefusal::Link.into());
    }
    let fit = super::para_notes::fit_para(q, &view.text)?;
    let to_in = super::para_notes::inner_at(&fit, to_f)?;
    let inner_to = fit.inner_text(&view.text);
    if inner_to.chars().take(to_in).any(|c| c == NOTE_CH) {
        return Err(ParaRefusal::Note.into());
    }
    if inner_to.chars().take(to_in).any(|c| c == PIC_CH) {
        return Err(ParaRefusal::Object.into());
    }
    // The blocks after the first, the last one included, leave (last first).
    let mut gone: Vec<El> = Vec::new();
    if n == 1 {
        for i in (first + 1..=last).rev() {
            gone.push(doc.remove_block(i)?);
        }
    } else {
        let block = doc.block_mut(a[0])?;
        let parent = at_mut(block, &a[1..n - 1])?;
        for i in (first + 1..=last).rev() {
            let ci = el_index(parent, i).ok_or("paragraph path")?;
            let Node::El(e) = parent.children.remove(ci) else {
                unreachable!("element index")
            };
            gone.push(e);
        }
    }
    gone.reverse();
    let mut q = gone.pop().ok_or("paragraph path")?;
    let lt = LayoutText::of(&q);
    let cut = cut_index(&mut q, lt.at(to_in), lt.run_len)?;
    let mut tail = q.children.split_off(cut);
    // Deleted text right before the range's end stays with the text after it.
    while q.children.last().is_some_and(stays) {
        tail.insert(0, q.children.pop().expect("last child"));
    }
    let mut kept = Vec::new();
    let block = doc.block_mut(a[0])?;
    let p = at_mut(block, &a[1..])?;
    let lt = LayoutText::of(p);
    let cut = cut_index(p, lt.at(from_in), lt.run_len)?;
    let mut removed = p.children.split_off(cut);
    if let Some(i) = removed
        .iter()
        .position(|n| matches!(n, Node::El(e) if e.local() == "pPr"))
    {
        p.children.insert(0, removed.remove(i));
    }
    // Deleted text right after the range's start stays with the text before it.
    while removed.first().is_some_and(stays) {
        p.children.push(removed.remove(0));
    }
    markers(&removed, &mut kept);
    for e in &gone {
        marker_els(e, &mut kept);
    }
    let head: Vec<Node> = q
        .children
        .into_iter()
        .filter(|c| !matches!(c, Node::El(e) if e.local() == "pPr"))
        .collect();
    // A hidden note reference in what goes (the layout reads none) is refused too.
    let note = |n: &Node| {
        let mut hit = false;
        if let Node::El(e) = n {
            e.walk(&mut |x| hit |= super::para_notes::is_note(x));
        }
        hit
    };
    if removed.iter().chain(&head).any(note) {
        return Err(ParaRefusal::Note.into());
    }
    if removed.iter().chain(&head).any(revised) {
        return Err(ParaRefusal::TrackedInside.into());
    }
    markers(&head, &mut kept);
    p.children.extend(kept);
    p.children.extend(tail);
    let chars = |s: &str, r: std::ops::Range<usize>| -> String {
        s.chars().skip(r.start).take(r.end - r.start).collect()
    };
    let text = format!(
        "{}{}",
        chars(from_text, 0..from_off),
        chars(to_text, to_off..to_text.chars().count())
    );
    let inner = format!(
        "{}{}",
        chars(&inner_from, 0..from_in),
        chars(&inner_to, to_in..inner_to.chars().count())
    );
    if LayoutText::of(p).text != inner {
        return Err(ParaRefusal::Unsupported("range-text-mismatch").into());
    }
    Ok((doc, blocks_before, text))
}

/// Removes the text from character `from_off` of body paragraph `from` (read as `from_text`)
/// to character `to_off` of the later paragraph `to` (read as `to_text`) and joins the two;
/// see the module docs.
#[allow(clippy::too_many_arguments)]
pub fn delete_range(
    input: &[u8],
    from: u32,
    from_text: &str,
    from_off: usize,
    to: u32,
    to_text: &str,
    to_off: usize,
) -> Result<RangeDeleted, ParaError> {
    let (mut doc, blocks_before, text) =
        range_edit(input, from, from_text, from_off, to, to_text, to_off)?;
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!(
            "deleted from paragraph {} to paragraph {}",
            from + 1,
            to + 1
        ),
    )?;
    edited.bytes = doc.save()?;
    Ok(RangeDeleted {
        edited,
        text,
        junction: from_off,
    })
}

/// Read-only: whether [`delete_range`] would remove this range; the joined text.
#[allow(clippy::too_many_arguments)]
pub fn check_range(
    input: &[u8],
    from: u32,
    from_text: &str,
    from_off: usize,
    to: u32,
    to_text: &str,
    to_off: usize,
) -> Result<String, ParaError> {
    range_edit(input, from, from_text, from_off, to, to_text, to_off).map(|(_, _, t)| t)
}

/// Puts back paragraphs `index..index + count` of `snapshot` (the file before an edit, with
/// the tables between them) in place of paragraph `index` of `input`, read as `expected`:
/// the undo of [`delete_range`] and [`delete_break`].
pub fn restore_paragraphs(
    input: &[u8],
    snapshot: &[u8],
    index: u32,
    expected: &str,
    count: u32,
) -> Result<Restored, ParaError> {
    if count == 0 {
        return Err(ParaRefusal::Unsupported("restore-empty").into());
    }
    let mut old = Document::open(snapshot.to_vec())?;
    let (a, _) = paragraph_path_tracked(&mut old, index)?;
    let (b, _) = paragraph_path_tracked(&mut old, index + count - 1)?;
    let n = a.len();
    if b.len() != n || a[..n - 1] != b[..n - 1] || b[n - 1] < a[n - 1] {
        return Err(ParaRefusal::Unsupported("restore-not-siblings").into());
    }
    let back: Vec<El> = if n == 1 {
        (a[0]..=b[0])
            .map(|i| old.block(i).cloned())
            .collect::<Result<_, _>>()?
    } else {
        let parent = at_ref(old.block(a[0])?, &a[1..n - 1])?;
        (a[n - 1]..=b[n - 1])
            .map(|i| nth_el(parent, i).cloned().ok_or("paragraph path"))
            .collect::<Result<_, _>>()?
    };
    let text =
        super::para_notes::shown(&LayoutText::of(back.first().ok_or("paragraph path")?).text);
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let (c, _) = paragraph_path_tracked(&mut doc, index)?;
    // Everything before the paragraph is as it was: it sits where the first one did.
    if c != a {
        return Err(ParaRefusal::Unsupported("restore-moved").into());
    }
    let p = at_ref(doc.block(c[0])?, &c[1..])?;
    inspect_in(p, &View::of(p, expected)?.text, Mode::Tracked)?;
    if n == 1 {
        doc.remove_block(c[0])?;
        for (i, e) in back.into_iter().enumerate() {
            doc.insert_block(c[0] + i, e)?;
        }
    } else {
        let block = doc.block_mut(c[0])?;
        let parent = at_mut(block, &c[1..n - 1])?;
        let ci = el_index(parent, c[n - 1]).ok_or("paragraph path")?;
        parent.children.remove(ci);
        for (i, e) in back.into_iter().enumerate() {
            parent.children.insert(ci + i, Node::El(e));
        }
    }
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!("restored paragraphs {} to {}", index + 1, index + count),
    )?;
    edited.bytes = doc.save()?;
    Ok(Restored { edited, text })
}

#[cfg(test)]
#[path = "para_delete_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "para_delete_tracked_tests.rs"]
mod tracked_tests;
