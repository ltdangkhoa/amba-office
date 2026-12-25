//! Where an owner paragraph edit counts its paragraph indexes from (W3, F-w3-hdr-txbx).
//!
//! The Word page view edits body paragraphs by the layout's index. A paragraph of a header or
//! footer is addressed by the part's name and its index inside the part (counted as the body
//! is: document order, table cells included); a paragraph of a text box by the body paragraph
//! that holds it, the text box's ordinal inside that paragraph and the index inside the text
//! box. [`ParaScope`] names the container the index counts in. Every owner edit
//! ([`super::para_edit`], [`super::para_split`], [`super::para_delete`],
//! [`super::owner_format`]) runs on the document it opened, so [`within`] sets the scope for
//! the calls inside it (this thread only) and [`Document::open`] picks it up: the same code
//! then edits, splits, joins and formats a header paragraph or a text-box paragraph, and the
//! body addresses stay as they were.
//!
//! A footnote or endnote paragraph (F-w-edit WE2) is addressed by the notes part, the note's
//! `w:id` and the index inside the note: the note element is then the "body".
//!
//! A header, footer or note edit changes only that part (the gate is told through
//! `DocScope::stories`); a text-box edit changes the body block that holds the text box.

use std::cell::RefCell;

use crate::verifier::xml::El;

use super::Document;
use crate::opc::EResult;

/// The container paragraph indexes count in.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ParaScope {
    /// The body (the layout's paragraph index).
    #[default]
    Body,
    /// A header or footer part, by its part name (`word/header1.xml`).
    Part(String),
    /// A text box: the body paragraph that holds it and its ordinal there
    /// ([`textbox_routes`]).
    TextBox { host: u32, ordinal: u32 },
    /// A footnote or endnote (F-w-edit WE2): the notes part (`word/footnotes.xml`) and the
    /// note's `w:id`; indexes count the note's paragraphs.
    Note { part: String, id: String },
}

thread_local! {
    static AMBIENT: RefCell<Option<ParaScope>> = const { RefCell::new(None) };
}

/// Runs `f` with `scope` as the scope of every [`Document`] it opens (on this thread).
pub fn within<T>(scope: &ParaScope, f: impl FnOnce() -> T) -> T {
    struct Reset(Option<ParaScope>);
    impl Drop for Reset {
        fn drop(&mut self) {
            AMBIENT.with(|a| *a.borrow_mut() = self.0.take());
        }
    }
    let prev = AMBIENT.with(|a| a.borrow_mut().replace(scope.clone()));
    let _reset = Reset(prev);
    f()
}

/// The scope [`within`] set on this thread; the body when there is none.
pub fn current() -> ParaScope {
    AMBIENT.with(|a| a.borrow().clone().unwrap_or(ParaScope::Body))
}

/// Gives a freshly opened document the ambient scope.
pub(crate) fn apply_ambient(mut doc: Document) -> EResult<Document> {
    match AMBIENT.with(|a| a.borrow().clone()) {
        Some(ParaScope::Part(p)) => doc.focus(&p)?,
        Some(ParaScope::Note { part, id }) => doc.focus_note(&part, &id)?,
        Some(s @ ParaScope::TextBox { .. }) => doc.scope = s,
        _ => {}
    }
    Ok(doc)
}

/// The `w:footnote` / `w:endnote` with `w:id` `id` of a notes part's root: an ordinary note,
/// never the separators (`w:type` other than `normal`).
pub(super) fn note_index(root: &El, id: &str) -> Option<usize> {
    root.els().position(|e| {
        matches!(e.local(), "footnote" | "endnote")
            && super::attr(e, "id") == Some(id)
            && super::attr(e, "type").is_none_or(|t| t == "normal")
    })
}

/// The routes (element-index paths) from `host`, a body paragraph, to each of its text boxes'
/// `w:txbxContent`, in document order. A text box is a `wps:wsp`'s `wps:txbx`; the
/// `mc:Fallback` copy of a text box (VML) is not one, because the layout shows the other.
pub fn textbox_routes(host: &El) -> Vec<Vec<usize>> {
    fn walk(e: &El, parent: &str, path: &mut Vec<usize>, out: &mut Vec<Vec<usize>>, depth: usize) {
        if depth > 32 {
            return;
        }
        for (i, c) in e.els().enumerate() {
            if c.local() == "Fallback" {
                continue;
            }
            path.push(i);
            if c.local() == "txbxContent" && e.local() == "txbx" && parent == "wsp" {
                out.push(path.clone());
            }
            walk(c, e.local(), path, out, depth + 1);
            path.pop();
        }
    }
    let mut out = Vec::new();
    walk(host, "", &mut Vec::new(), &mut out, 0);
    out
}

/// The outermost `w:txbxContent` elements below `e`, in document order.
fn top_boxes<'a>(e: &'a El, out: &mut Vec<&'a El>) {
    for c in e.els() {
        if c.local() == "txbxContent" {
            out.push(c);
        } else {
            top_boxes(c, out);
        }
    }
}

fn top_boxes_mut<'a>(e: &'a mut El, out: &mut Vec<&'a mut El>) {
    for c in e.els_mut() {
        if c.local() == "txbxContent" {
            out.push(c);
        } else {
            top_boxes_mut(c, out);
        }
    }
}

/// Keeps the `mc:Fallback` (VML) copy of every text box below `host` in step with its
/// `mc:Choice` (DrawingML `wps`) text box. Word shows the Choice, but older readers and the
/// "compatibility" rendering show the Fallback, so a stale copy would show text the owner
/// replaced. The Fallback's `w:txbxContent` takes a copy of the Choice's content when both
/// have the same number of text boxes; when the shapes do not pair up, the Fallback is
/// dropped (it is optional) rather than left to disagree. Returns whether anything changed.
pub(super) fn sync_fallbacks(host: &mut El) -> bool {
    let mut changed = false;
    host.walk_mut(&mut |e| {
        if e.local() != "AlternateContent" {
            return;
        }
        let src: Vec<Vec<crate::verifier::xml::Node>> = match e.child("Choice") {
            Some(c) => {
                let mut v = Vec::new();
                top_boxes(c, &mut v);
                v.iter().map(|b| b.children.clone()).collect()
            }
            None => return,
        };
        let mut drop_fallback = false;
        match e.child_mut("Fallback") {
            None => return,
            Some(fb) => {
                let mut dst = Vec::new();
                top_boxes_mut(fb, &mut dst);
                if dst.is_empty() {
                    return;
                }
                if dst.len() == src.len() {
                    for (d, s) in dst.into_iter().zip(src) {
                        d.children = s;
                        changed = true;
                    }
                } else {
                    drop_fallback = true;
                }
            }
        }
        if drop_fallback {
            e.children.retain(
                |n| !matches!(n, crate::verifier::xml::Node::El(x) if x.local() == "Fallback"),
            );
            changed = true;
        }
    });
    changed
}

impl Document {
    /// After an edit inside a text box: syncs the Fallback copies of the text boxes of the
    /// host paragraph ([`sync_fallbacks`]).
    pub(super) fn sync_text_box_fallbacks(&mut self) -> EResult<()> {
        let ParaScope::TextBox { host, .. } = self.scope.clone() else {
            return Ok(());
        };
        let Some((path, _)) = super::para_edit::locate_paragraph(self.body()?, host) else {
            return Ok(());
        };
        let block = self.block_raw_mut(path[0])?;
        let mut el = block;
        for &i in &path[1..] {
            el = match super::nth_el_mut(el, i) {
                Some(e) => e,
                None => return Ok(()),
            };
        }
        sync_fallbacks(el);
        Ok(())
    }
}

#[cfg(test)]
#[path = "target_tests.rs"]
mod tests;
