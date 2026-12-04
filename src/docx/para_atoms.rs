//! What the light text edit types around but never into (the W3 typing sweep): fields and
//! hyperlinks of a paragraph, as run-text ranges ([`segments`] indexes).
//!
//! A field (complex `w:fldChar` begin … end, or `w:fldSimple`) is one span: its result text
//! is never changed by a keystroke, and text typed at its edge goes beside it as a run of its
//! own, never between its `fldChar`s. A field nested in another field's instruction is part
//! of the outer one; the text the instruction holds (a nested field's result) is not text the
//! layout reads, so it is `hidden`. A paragraph where a field begins or ends without the other
//! end (a table of contents spans paragraphs) is refused as a field.
//!
//! A top-level hyperlink is a span too: text typed inside it stays in it, text typed at its
//! start or end goes outside it (as Word and Google Docs do), so the link does not grow.
//!
//! A tracked insertion or move (`w:ins`, `w:moveTo`) is a span the same way: text typed at its
//! edge goes outside it (WT1); text typed inside one stays in it, as Word does with track
//! changes off (WTC1). A deletion
//! (`w:del`, `w:moveFrom`) reads as no text: it is a point of the run text.

use crate::verifier::xml::{El, Node};

use super::para_edit::ParaRefusal;
use super::text::{at_path_mut, item_chars, path_ref, text_run, Seg, CONTAINERS};

/// A child element: `path` leads from the paragraph to its parent, `index` is its child index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Anchor {
    pub path: Vec<usize>,
    pub index: usize,
}

/// A span of the run text `[start, end)`, from element `first` to element `last`.
#[derive(Clone, Debug)]
pub(super) struct Span {
    pub start: usize,
    pub end: usize,
    pub first: Anchor,
    pub last: Anchor,
}

/// The fields and hyperlinks of a paragraph.
#[derive(Default, Debug)]
pub(super) struct Atoms {
    pub fields: Vec<Span>,
    pub links: Vec<Span>,
    /// Tracked insertions and moves (`w:ins`, `w:moveTo`), at any depth.
    pub revisions: Vec<Span>,
    /// Tracked deletions (`w:del`, `w:moveFrom`): the run-text index where each sits.
    pub deletions: Vec<(usize, Anchor)>,
    /// Run-text indexes inside a field's instruction (the layout does not read them).
    pub hidden: Vec<usize>,
    /// A field begins or ends outside the paragraph (a table of contents spans several).
    pub unbalanced: bool,
}

struct Open {
    start: usize,
    first: Anchor,
    separated: bool,
}

fn fld_type(x: &El) -> Option<&str> {
    x.attrs
        .iter()
        .find(|(k, _)| crate::verifier::xml::local(k) == "fldCharType")
        .map(|(_, v)| v.as_str())
}

fn walk(e: &El, path: &mut Vec<usize>, pos: &mut usize, open: &mut Vec<Open>, out: &mut Atoms) {
    for (ci, n) in e.children.iter().enumerate() {
        let Node::El(c) = n else { continue };
        match c.local() {
            "r" => {
                for x in c.els() {
                    if x.local() == "fldChar" {
                        let here = Anchor {
                            path: path.clone(),
                            index: ci,
                        };
                        match fld_type(x) {
                            Some("begin") => open.push(Open {
                                start: *pos,
                                first: here,
                                separated: false,
                            }),
                            Some("separate") => {
                                if let Some(f) = open.last_mut() {
                                    f.separated = true;
                                }
                            }
                            Some("end") => {
                                let Some(f) = open.pop() else {
                                    out.unbalanced = true;
                                    continue;
                                };
                                if open.is_empty() {
                                    out.fields.push(Span {
                                        start: f.start,
                                        end: *pos,
                                        first: f.first,
                                        last: here,
                                    });
                                }
                            }
                            _ => {}
                        }
                    } else if let Some((chars, _)) = item_chars(x) {
                        if open.iter().any(|f| !f.separated) {
                            out.hidden.extend(*pos..*pos + chars.len());
                        }
                        *pos += chars.len();
                    }
                }
            }
            l if CONTAINERS.contains(&l) => {
                let start = *pos;
                path.push(ci);
                walk(c, path, pos, open, out);
                path.pop();
                let at = Anchor {
                    path: path.clone(),
                    index: ci,
                };
                let span = Span {
                    start,
                    end: *pos,
                    first: at.clone(),
                    last: at,
                };
                match l {
                    "fldSimple" if open.is_empty() => out.fields.push(span),
                    "hyperlink" if path.is_empty() => out.links.push(span),
                    "ins" | "moveTo" => out.revisions.push(span),
                    _ => {}
                }
            }
            "del" | "moveFrom" => out.deletions.push((
                *pos,
                Anchor {
                    path: path.clone(),
                    index: ci,
                },
            )),
            _ => {}
        }
    }
}

/// The fields and top-level hyperlinks of paragraph `p`.
pub(super) fn atoms(p: &El) -> Atoms {
    let mut out = Atoms::default();
    let mut open = Vec::new();
    walk(p, &mut Vec::new(), &mut 0, &mut open, &mut out);
    out.unbalanced |= !open.is_empty();
    out
}

/// Why an inline or block content control keeps its text from the light editor: a drop-down,
/// date, picture, check box or other non-text control, a locked, data-bound or placeholder
/// one ([`ParaRefusal::Control`]); None for a plain or rich text control.
pub(super) fn sdt_refusal(sdt: &El) -> Option<ParaRefusal> {
    let pr = sdt.child("sdtPr")?;
    let locked = pr.child("lock").is_some_and(|l| {
        l.attrs.iter().any(|(k, v)| {
            crate::verifier::xml::local(k) == "val"
                && matches!(v.as_str(), "contentLocked" | "sdtContentLocked")
        })
    });
    let special = pr.els().any(|x| {
        matches!(
            x.local(),
            "dropDownList"
                | "comboBox"
                | "date"
                | "picture"
                | "checkbox"
                | "docPartList"
                | "citation"
                | "bibliography"
                | "equation"
                | "group"
                | "showingPlcHdr"
                | "dataBinding"
        )
    });
    (locked || special).then_some(ParaRefusal::Control)
}

impl Atoms {
    /// Whether run-text range `[s, e)` (an insertion when `s == e`) changes a field's text.
    pub fn touches_field(&self, s: usize, e: usize) -> bool {
        self.fields.iter().any(|f| {
            if s == e {
                f.start < s && s < f.end
            } else {
                s < f.end && e > f.start
            }
        })
    }

    /// Where text typed at run-text index `r` goes when `r` is a field's, link's or tracked
    /// insertion's edge: after the widest span ending there, else before the widest one
    /// starting there; None when the ordinary insertion (after the character before) is right.
    pub fn edge(&self, r: usize) -> Option<(Anchor, bool)> {
        let spans = || self.links.iter().chain(&self.fields).chain(&self.revisions);
        if let Some(s) = spans()
            .filter(|s| s.end == r)
            .max_by_key(|s| s.end - s.start)
        {
            return Some((s.last.clone(), true));
        }
        spans()
            .filter(|s| s.start == r)
            .max_by_key(|s| s.end - s.start)
            .map(|s| (s.first.clone(), false))
    }

    /// The fields' texts, in order (the edit's check that none changed).
    pub fn field_texts(&self, chars: &[char]) -> Vec<String> {
        self.fields
            .iter()
            .map(|f| {
                chars[f.start.min(chars.len())..f.end.min(chars.len())]
                    .iter()
                    .collect()
            })
            .collect()
    }
}

/// Whether the field from `first` to `last` (children of `container`) is a page number:
/// `PAGE`, `NUMPAGES` or `SECTIONPAGES`.
fn is_page_number(container: &El, first: usize, last: usize) -> bool {
    let mut instr = String::new();
    for n in &container.children[first..=last] {
        let Node::El(e) = n else { continue };
        if e.local() == "fldSimple" {
            instr.push_str(super::attr(e, "instr").unwrap_or_default());
        } else {
            for x in e.els().filter(|x| x.local() == "instrText") {
                instr.push_str(&x.text());
            }
        }
    }
    let word = instr.split_whitespace().next().unwrap_or_default();
    ["PAGE", "NUMPAGES", "SECTIONPAGES"]
        .iter()
        .any(|k| word.eq_ignore_ascii_case(k))
}

/// Removes the page-number fields whose whole result lies in layout range `[a, b)` of
/// paragraph `p` (Backspace or Delete over a page number, WPG1); returns how many layout
/// characters went. Other fields, and one only partly in the range, stay (the edit then
/// refuses them as fields).
pub(super) fn remove_page_fields(p: &mut El, a: usize, b: usize) -> usize {
    let lt = super::para_text::LayoutText::of(p);
    let Some((s, e)) = (a < b).then(|| lt.range(a, b)).flatten() else {
        return 0;
    };
    let mut whole: Vec<Span> = atoms(p)
        .fields
        .into_iter()
        .filter(|f| f.start < f.end && s <= f.start && f.end <= e && f.first.path == f.last.path)
        .filter(|f| is_page_number(path_ref(p, &f.first.path), f.first.index, f.last.index))
        .collect();
    // Last first, so the anchors of the earlier ones stay right.
    whole.sort_by_key(|f| std::cmp::Reverse(f.start));
    let mut gone = 0;
    for f in whole {
        gone += lt.layout_of(f.end) - lt.layout_of(f.start);
        at_path_mut(p, &f.first.path)
            .children
            .drain(f.first.index..=f.last.index);
    }
    gone
}

/// `w:rPr` of the run holding run-text character `k`.
pub(super) fn rpr_at(p: &El, segs: &[Seg], k: usize) -> Option<El> {
    let s = segs.iter().find(|s| k >= s.start && k < s.start + s.len)?;
    match path_ref(p, &s.path).children.get(s.run) {
        Some(Node::El(r)) => r.child("rPr").cloned(),
        _ => None,
    }
}

/// Inserts `text` as a run of its own right before (`after == false`) or after element `at`,
/// with the properties of the text next to that edge outside the span.
pub(super) fn insert_beside(
    p: &mut El,
    segs: &[Seg],
    at: &Anchor,
    after: bool,
    r: usize,
    text: &str,
) {
    // The character outside the span on this side, else the one inside it.
    let outside = if after { Some(r) } else { r.checked_sub(1) };
    let inside = if after { r.saturating_sub(1) } else { r };
    // A note reference's look (superscript) is not carried over to typed text.
    let of = |k: usize| {
        let x = rpr_at(p, segs, k)?;
        if super::para_notes::is_note_at(p, segs, k) {
            super::para_notes::plain(x)
        } else {
            Some(x)
        }
    };
    let mut rpr = outside.and_then(of).or_else(|| of(inside));
    if let Some(x) = rpr.as_mut() {
        // A link's character style stays with the link.
        x.children.retain(|n| {
            !matches!(n, Node::El(e) if e.local() == "rStyle"
                && e.attrs.iter().any(|(_, v)| v.eq_ignore_ascii_case("Hyperlink")))
        });
        x.children.retain(|n| {
            !matches!(n, Node::El(e) if matches!(e.local(), "ins" | "del" | "moveFrom" | "moveTo" | "rPrChange"))
        });
    }
    let container = at_path_mut(p, &at.path);
    let i = (at.index + usize::from(after)).min(container.children.len());
    container
        .children
        .insert(i, Node::El(text_run(rpr.as_ref(), text)));
}

#[cfg(test)]
#[path = "para_atoms_tests.rs"]
mod tests;
