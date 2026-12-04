//! Accepting and rejecting tracked changes of the body (TASK-859, the Word page view's review
//! pane), as Word does:
//!
//! * an insertion (`w:ins`, `w:moveTo`) accepted is unwrapped, rejected is removed with its
//!   content; a deletion (`w:del`, `w:moveFrom`) accepted is removed with its content,
//!   rejected is unwrapped and its `w:delText` / `w:delInstrText` become text again;
//! * a property change (`w:rPrChange`, `w:pPrChange`, `w:tblPrChange`, `w:trPrChange`,
//!   `w:tcPrChange`, `w:tblPrExChange`, `w:tblGridChange`, `w:sectPrChange`) accepted is
//!   dropped, rejected puts the old properties back (paragraph-mark revisions, a paragraph's
//!   run properties and section properties, and row and cell revision markers stay);
//! * a paragraph mark: accepting its deletion or rejecting its insertion joins the paragraph
//!   with the next one (the next paragraph's properties win, as in
//!   [`crate::verifier::revisions::accept_all`]); otherwise only its marker goes. A paragraph
//!   that ends a section, or one not followed by a paragraph, keeps its mark;
//! * a table row: accepting its deletion or rejecting its insertion removes the row (and the
//!   table when no row is left); otherwise only its marker goes.
//!
//! Changes are addressed by their `w:id` (the layout lists them, [`crate::docx_layout::Revision`]),
//! or all at once. Only the main document's body is reviewed; headers, footers and notes keep
//! their changes. Move ranges left without moved content lose their range markers.

use std::collections::BTreeSet;

use crate::verifier::xml::{El, Node};

use super::para_edit::{ParaError, ParaRefusal};
use super::{attr, Document};
use crate::edit_docx::DocEdited;

/// Accept or reject.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewAction {
    Accept,
    Reject,
}

/// Which changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewTarget {
    All,
    Ids(Vec<String>),
}

/// A review written: the package ready for the gate and how many changes it resolved.
pub struct Reviewed {
    pub edited: DocEdited,
    pub count: usize,
}

const PROP_CHANGES: [&str; 8] = [
    "rPrChange",
    "pPrChange",
    "tblPrChange",
    "trPrChange",
    "tcPrChange",
    "tblPrExChange",
    "tblGridChange",
    "sectPrChange",
];
const INSERTS: [&str; 2] = ["ins", "moveTo"];
const DELETES: [&str; 2] = ["del", "moveFrom"];
/// Elements between two paragraphs that do not stop a join.
const BETWEEN: [&str; 6] = [
    "bookmarkStart",
    "bookmarkEnd",
    "commentRangeStart",
    "commentRangeEnd",
    "permStart",
    "permEnd",
];

struct Review<'a> {
    action: ReviewAction,
    target: &'a ReviewTarget,
    /// Ids resolved (acted on, or removed with content that was acted on).
    hits: BTreeSet<String>,
    count: usize,
    /// A section's properties change was acted on in the current block.
    sect: bool,
}

impl Review<'_> {
    fn wants(&self, e: &El) -> bool {
        match self.target {
            ReviewTarget::All => true,
            ReviewTarget::Ids(ids) => attr(e, "id").is_some_and(|id| ids.iter().any(|x| x == id)),
        }
    }

    /// Whether to act on revision element `e` (counted when so).
    fn take(&mut self, e: &El) -> bool {
        if !self.wants(e) {
            return false;
        }
        self.hits.insert(attr(e, "id").unwrap_or("").to_string());
        self.count += 1;
        true
    }

    /// Revisions inside content that goes away are resolved with it.
    fn absorb(&mut self, e: &El) {
        e.walk(&mut |x| {
            let l = x.local();
            if INSERTS.contains(&l) || DELETES.contains(&l) || PROP_CHANGES.contains(&l) {
                if let Some(id) = attr(x, "id") {
                    self.hits.insert(id.to_string());
                }
            }
        });
    }

    /// The content element `e` after the review.
    fn element(&mut self, e: &mut El) {
        // Property changes held by `e` itself.
        if let Some(i) = e
            .children
            .iter()
            .position(|n| matches!(n, Node::El(c) if PROP_CHANGES.contains(&c.local())))
        {
            let Node::El(c) = &e.children[i] else {
                unreachable!("element")
            };
            if self.take(c) {
                if c.local() == "sectPrChange" {
                    self.sect = true;
                }
                let Node::El(c) = e.children.remove(i) else {
                    unreachable!("element")
                };
                if self.action == ReviewAction::Reject {
                    restore(e, &c);
                }
            }
        }
        self.joins(&mut e.children);
        let markers_here = matches!(e.local(), "rPr" | "trPr");
        let mut kids = Vec::with_capacity(e.children.len());
        for n in std::mem::take(&mut e.children) {
            let Node::El(mut c) = n else {
                kids.push(n);
                continue;
            };
            let l = c.local().to_string();
            let wrapper =
                !markers_here && (INSERTS.contains(&l.as_str()) || DELETES.contains(&l.as_str()));
            if wrapper && self.take(&c) {
                let keep = INSERTS.contains(&l.as_str()) == (self.action == ReviewAction::Accept);
                if keep {
                    self.element(&mut c);
                    if DELETES.contains(&l.as_str()) {
                        undelete(&mut c);
                    }
                    kids.extend(c.children);
                } else {
                    self.absorb(&c);
                }
                continue;
            }
            if l == "tr" {
                if let Some(drop) = self.row(&mut c) {
                    if drop {
                        self.absorb(&c);
                        continue;
                    }
                }
            }
            self.element(&mut c);
            kids.push(Node::El(c));
        }
        e.children = kids;
    }

    /// A row's own insertion or deletion: `Some(true)` when the row goes, `Some(false)` when
    /// its marker went, `None` when it is not reviewed.
    fn row(&mut self, tr: &mut El) -> Option<bool> {
        let trpr = tr.child_mut("trPr")?;
        let i = trpr
            .children
            .iter()
            .position(|n| matches!(n, Node::El(c) if matches!(c.local(), "ins" | "del")))?;
        let Node::El(m) = &trpr.children[i] else {
            unreachable!("element")
        };
        let inserted = m.local() == "ins";
        if !self.take(m) {
            return None;
        }
        trpr.children.remove(i);
        Some(inserted != (self.action == ReviewAction::Accept))
    }

    /// Paragraph-mark revisions of the paragraphs in `nodes`: the marker goes, and the
    /// paragraph joins the next one when the mark itself goes.
    fn joins(&mut self, nodes: &mut Vec<Node>) {
        let mut i = 0;
        while i < nodes.len() {
            let Node::El(p) = &mut nodes[i] else {
                i += 1;
                continue;
            };
            if p.local() != "p" {
                i += 1;
                continue;
            }
            let Some(join) = self.mark(p) else {
                i += 1;
                continue;
            };
            if join && !has_sect(p) {
                if let Some(j) = next_paragraph(nodes, i) {
                    let Node::El(p) = nodes.remove(i) else {
                        unreachable!("element")
                    };
                    let Node::El(q) = &mut nodes[j - 1] else {
                        unreachable!("element")
                    };
                    join_into(p, q);
                    continue;
                }
            }
            i += 1;
        }
    }

    /// The paragraph-mark revision of `p`, if reviewed: its marker removed; whether the mark
    /// itself goes (the paragraph joins the next one).
    fn mark(&mut self, p: &mut El) -> Option<bool> {
        let rpr = p.child_mut("pPr")?.child_mut("rPr")?;
        let i = rpr.children.iter().position(|n| {
            matches!(n, Node::El(c) if INSERTS.contains(&c.local()) || DELETES.contains(&c.local()))
        })?;
        let Node::El(m) = &rpr.children[i] else {
            unreachable!("element")
        };
        let inserted = INSERTS.contains(&m.local());
        if !self.take(m) {
            return None;
        }
        rpr.children.remove(i);
        Some(inserted != (self.action == ReviewAction::Accept))
    }
}

fn has_sect(p: &El) -> bool {
    p.child("pPr").is_some_and(|x| x.child("sectPr").is_some())
}

/// Index of the paragraph after `nodes[i]` when only bookmarks and the like stand between.
fn next_paragraph(nodes: &[Node], i: usize) -> Option<usize> {
    for (k, n) in nodes.iter().enumerate().skip(i + 1) {
        match n {
            Node::El(e) if e.local() == "p" => return Some(k),
            Node::El(e) if BETWEEN.contains(&e.local()) => {}
            Node::El(_) => return None,
            _ => {}
        }
    }
    None
}

/// `p`'s content goes to the start of `q` (after its properties).
fn join_into(p: El, q: &mut El) {
    let content: Vec<Node> = p
        .children
        .into_iter()
        .filter(|n| !matches!(n, Node::El(x) if x.local() == "pPr"))
        .collect();
    let at = q
        .children
        .iter()
        .position(|n| matches!(n, Node::El(x) if x.local() == "pPr"))
        .map(|k| k + 1)
        .unwrap_or(0);
    q.children.splice(at..at, content);
}

/// Deleted text of a rejected deletion reads as text again.
fn undelete(e: &mut El) {
    e.walk_mut(&mut |x| {
        let rename = match x.local() {
            "delText" => "t",
            "delInstrText" => "instrText",
            _ => return,
        };
        x.name = match x.name.rsplit_once(':') {
            Some((pre, _)) => format!("{pre}:{rename}"),
            None => rename.to_string(),
        };
    });
}

/// Puts the old properties recorded in `change` back into `props`; the elements a property
/// change does not record stay (in schema order: in front or at the end).
fn restore(props: &mut El, change: &El) {
    let old: Vec<Node> = change
        .els()
        .next()
        .map(|o| o.children.clone())
        .unwrap_or_default();
    let (keep, front): (&[&str], bool) = match props.local() {
        "rPr" => (&["ins", "del", "moveFrom", "moveTo"], true),
        "pPr" => (&["rPr", "sectPr"], false),
        "trPr" => (&["ins", "del"], false),
        "tcPr" => (&["cellIns", "cellDel", "cellMerge"], false),
        "sectPr" => (&["headerReference", "footerReference"], true),
        _ => (&[], false),
    };
    let kept: Vec<Node> = props
        .children
        .iter()
        .filter(|n| matches!(n, Node::El(c) if keep.contains(&c.local())))
        .cloned()
        .collect();
    props.children = if front {
        kept.into_iter().chain(old).collect()
    } else {
        old.into_iter().chain(kept).collect()
    };
}

/// Move ranges (`w:moveFromRangeStart` … `End`, `w:moveToRangeStart` … `End`) of `blocks`
/// with no moved content left between their start and end: their markers go.
fn drop_empty_move_ranges(blocks: &mut [El]) {
    // Document order of range starts/ends and moved content.
    let mut seq: Vec<(String, String)> = Vec::new();
    for b in blocks.iter() {
        b.walk(&mut |e| {
            let l = e.local();
            match l {
                "moveFromRangeStart" | "moveFromRangeEnd" | "moveToRangeStart"
                | "moveToRangeEnd" => {
                    seq.push((l.to_string(), attr(e, "id").unwrap_or("").to_string()))
                }
                "moveFrom" | "moveTo" => seq.push((l.to_string(), String::new())),
                _ => {}
            }
        });
    }
    let mut empty: BTreeSet<(String, String)> = BTreeSet::new();
    for (k, (l, id)) in seq.iter().enumerate() {
        let Some(side) = l.strip_suffix("RangeStart") else {
            continue;
        };
        let end = format!("{side}RangeEnd");
        let stop = seq[k + 1..]
            .iter()
            .position(|(x, i)| *x == end && i == id)
            .map(|p| k + 1 + p)
            .unwrap_or(seq.len());
        if !seq[k + 1..stop].iter().any(|(x, _)| x == side) {
            empty.insert((side.to_string(), id.clone()));
        }
    }
    if empty.is_empty() {
        return;
    }
    let gone = |e: &El| {
        let l = e.local();
        let side = l
            .strip_suffix("RangeStart")
            .or_else(|| l.strip_suffix("RangeEnd"));
        side.is_some_and(|s| {
            empty.contains(&(s.to_string(), attr(e, "id").unwrap_or("").to_string()))
        })
    };
    for b in blocks.iter_mut() {
        b.walk_mut(&mut |e| e.children.retain(|n| !matches!(n, Node::El(c) if gone(c))));
    }
}

/// Accepts or rejects the body's tracked changes `target` in `input` (see the module docs).
/// Refused with [`ParaRefusal::NotFound`] when there is no such change (none at all, or an id
/// that is not in the body).
pub fn review_changes(
    input: &[u8],
    action: ReviewAction,
    target: &ReviewTarget,
) -> Result<Reviewed, ParaError> {
    if matches!(target, ReviewTarget::Ids(ids) if ids.is_empty()) {
        return Err(ParaRefusal::NotFound.into());
    }
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.content_blocks()?;
    let mut r = Review {
        action,
        target,
        hits: BTreeSet::new(),
        count: 0,
        sect: false,
    };
    let body = doc.body_mut_raw()?;
    let mut blocks: Vec<El> = std::mem::take(&mut body.children)
        .into_iter()
        .filter_map(|n| match n {
            Node::El(e) => Some(e),
            _ => None,
        })
        .collect();
    let mut origin = std::mem::take(&mut doc.origin);
    let mut changed = BTreeSet::new();
    let mut page_setup = BTreeSet::new();

    // Paragraph marks between body blocks first (a join removes a block).
    let mut i = 0;
    while i < blocks.len() {
        if blocks[i].local() != "p" {
            i += 1;
            continue;
        }
        let Some(join) = r.mark(&mut blocks[i]) else {
            i += 1;
            continue;
        };
        changed.extend(origin[i]);
        let next = blocks.get(i + 1).is_some_and(|q| q.local() == "p");
        if join && next && !has_sect(&blocks[i]) {
            let p = blocks.remove(i);
            changed.extend(origin.remove(i));
            changed.extend(origin[i]);
            join_into(p, &mut blocks[i]);
            continue;
        }
        i += 1;
    }
    // Then everything inside each block.
    let mut i = 0;
    while i < blocks.len() {
        let before = blocks[i].clone();
        r.sect = false;
        r.element(&mut blocks[i]);
        if r.sect {
            page_setup.extend(origin[i]);
        }
        if !same(&before, &blocks[i]) {
            changed.extend(origin[i]);
        }
        if blocks[i].local() == "tbl" && !blocks[i].els().any(|e| e.local() == "tr") {
            blocks.remove(i);
            changed.extend(origin.remove(i));
            continue;
        }
        i += 1;
    }
    let mut ranges = blocks.clone();
    drop_empty_move_ranges(&mut ranges);
    for (k, (b, after)) in blocks.iter_mut().zip(ranges).enumerate() {
        if !same(b, &after) {
            changed.extend(origin[k]);
            *b = after;
        }
    }

    if let ReviewTarget::Ids(ids) = target {
        if ids.iter().any(|id| !r.hits.contains(id)) {
            return Err(ParaRefusal::NotFound.into());
        }
    }
    if r.count == 0 {
        return Err(ParaRefusal::NotFound.into());
    }
    let body = doc.body_mut_raw()?;
    body.children = blocks.into_iter().map(Node::El).collect();
    doc.origin = origin;
    doc.changed.extend(changed);
    let scope = super::ops::DocScope {
        body_map: doc.origin.clone(),
        changed: doc.changed.clone(),
        page_setup,
        ..Default::default()
    };
    let blocks_after = doc.content_blocks()?;
    let verb = match action {
        ReviewAction::Accept => "accepted",
        ReviewAction::Reject => "rejected",
    };
    let count = r.count;
    Ok(Reviewed {
        edited: DocEdited {
            bytes: doc.save()?,
            untracked: None,
            scope,
            applied: vec![format!("{verb} {count} tracked change(s)")],
            blocks_before,
            blocks_after,
        },
        count,
    })
}

fn same(a: &El, b: &El) -> bool {
    let (mut x, mut y) = (String::new(), String::new());
    crate::verifier::xml::write_el(a, &mut x);
    crate::verifier::xml::write_el(b, &mut y);
    x == y
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod tests;
