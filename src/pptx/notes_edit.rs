//! Speaker notes typed as one plain text, as a notes pane holds them.
//!
//! The pane shows the notes without formats: a line for each paragraph and for each line break in
//! one, without the blanks around them (as [`crate::pptx_layout`] reads them). [`write_text`]
//! compares that text with the notes and writes only what changed, by the rules of
//! [`super::para_edit`]: every other run, link, field and line break stays, and a paragraph
//! without a change stays as it is in the file.
//!
//! - A new line is a new paragraph with the properties of the one it was typed in. Lines typed
//!   or deleted above a paragraph do not change its format.
//! - Blank paragraphs around the notes, which the pane does not show, stay until blank lines are
//!   typed or removed there.
//! - Content the pane does not show, such as a formula, stays unless the text on both sides of
//!   it is replaced in one go.
//! - A field whose shown text is edited becomes that text.

use std::collections::VecDeque;
use std::ops::Range;

use crate::docx::para_edit::text_diff;
use crate::text_changes::{text_changes, Change};
use crate::verifier::xml::{El, Node};

use super::para_atoms::{field_spans, fit_fields};
use super::para_edit::{build_para, look_of, push_typed, run_look};
use super::para_edit::{Item, Look, Part, Piece};

/// A paragraph of the notes, its items and its characters `[start, end)` in their text.
struct Para {
    el: El,
    its: Range<usize>,
    start: usize,
    end: usize,
}

/// The notes as they are in the file: `its` has one item of one character between paragraphs.
struct Notes {
    paras: Vec<Para>,
    its: Vec<Item>,
    text: String,
}

/// Writes `text` over the paragraphs of the notes' text body `tx`.
pub(super) fn write_text(tx: &mut El, text: &str) {
    let notes = Notes::read(tx);
    let new = with_blanks(&notes.text, text);
    if new == notes.text {
        return;
    }
    let changes = notes.changes(&new);
    let paras = Writer::new(&notes, &changes).write(&changes);
    let is_para = |n: &Node| matches!(n, Node::El(e) if e.local() == "p");
    let at = tx.children.iter().position(is_para);
    let at = at.unwrap_or(tx.children.len());
    tx.children.retain(|n| !is_para(n));
    tx.children.splice(at..at, paras.into_iter().map(Node::El));
}

/// The items of a paragraph. What the editor does not model is an atom with the text the pane
/// shows for it, which may be none.
fn items(p: &El) -> Vec<Item> {
    let shown = |c: &El| c.child("t").map(|t| t.text()).unwrap_or_default();
    p.els()
        .filter(|c| !matches!(c.local(), "pPr" | "endParaRPr"))
        .map(|c| {
            let plain = c.els().all(|e| matches!(e.local(), "rPr" | "t"));
            let (text, atom) = match c.local() {
                "br" => (None, false),
                "r" => (Some(shown(c)), !plain),
                "fld" => (Some(shown(c)), true),
                _ => (Some(String::new()), true),
            };
            Item {
                rpr: c.child("rPr").cloned(),
                text,
                field: atom.then(|| c.clone()),
            }
        })
        .collect()
}

/// The text to write for `new`, the text of the pane. The pane does not show the blanks around
/// the notes of a file, so those of `old`, the text in the file, stay where `new` has none.
/// They count as shown when `new` has blanks there or text typed after them, or when they are
/// all that differs: then the text is written as it is.
fn with_blanks(old: &str, new: &str) -> String {
    let core = old.trim();
    let typed = new.trim();
    if core.is_empty() || typed.is_empty() || typed == core {
        return new.to_string();
    }
    let head = |s: &str| s[..s.len() - s.trim_start().len()].to_string();
    let tail = |s: &str| s[s.trim_end().len()..].to_string();
    let (old_head, old_tail) = (head(old), tail(old));
    let (mut new_head, mut new_tail) = (head(new), tail(new));
    let before = typed.strip_suffix(core).map(tail).unwrap_or_default();
    let after = typed.strip_prefix(core).map(head).unwrap_or_default();
    let into_head = old_head.ends_with(&before) || before.ends_with(&old_head);
    let into_tail = old_tail.starts_with(&after) || after.starts_with(&old_tail);
    if new_head.is_empty() && (before.is_empty() || !into_head) {
        new_head = old_head;
    }
    if new_tail.is_empty() && (after.is_empty() || !into_tail) {
        new_tail = old_tail;
    }
    format!("{new_head}{typed}{new_tail}")
}

impl Notes {
    fn read(tx: &El) -> Self {
        let mut paras: Vec<Para> = Vec::new();
        let mut its = Vec::new();
        let mut text = String::new();
        let empty = El::new("a:p");
        let mut els: Vec<&El> = tx.els().filter(|e| e.local() == "p").collect();
        if els.is_empty() {
            els.push(&empty);
        }
        let mut at = 0;
        for el in els {
            if !paras.is_empty() {
                its.push(Item {
                    rpr: None,
                    text: Some("\n".into()),
                    field: None,
                });
                text.push('\n');
                at += 1;
            }
            let start = at;
            let first = its.len();
            for it in items(el) {
                at += it.chars();
                text.push_str(it.text.as_deref().unwrap_or("\n"));
                its.push(it);
            }
            paras.push(Para {
                el: el.clone(),
                its: first..its.len(),
                start,
                end: at,
            });
        }
        Self { paras, its, text }
    }

    /// The items of paragraph `k`.
    fn part(&self, k: usize) -> Part<'_> {
        let p = &self.paras[k];
        Part {
            its: &self.its[p.its.clone()],
            first: p.its.start,
            start: p.start,
        }
    }

    /// The paragraph that holds character `i` or ends before it.
    fn para_at(&self, i: usize) -> usize {
        self.paras.partition_point(|p| p.start <= i).max(1) - 1
    }

    fn starts_at(&self, i: usize) -> bool {
        self.paras[self.para_at(i)].start == i
    }

    fn ends_at(&self, i: usize) -> bool {
        self.paras[self.para_at(i)].end == i
    }

    /// The changes that make `new`: whole lines where they can be, and no field cut.
    fn changes(&self, new: &str) -> Vec<Change> {
        let old: Vec<char> = self.text.chars().collect();
        let fields = field_spans(&self.its);
        let place = |changes: Vec<Change>| {
            let mut out: Vec<Change> = Vec::with_capacity(changes.len());
            for change in changes {
                let from = out.last().map_or(0, |c| c.1 + 1);
                out.push(uncut(&fields, &old, self.as_lines(&old, change, from)));
            }
            out
        };
        let several = place(text_changes(&self.text, new, &fields));
        if several.windows(2).all(|w| w[0].1 < w[1].0) {
            return several;
        }
        place(vec![text_diff(&self.text, new)])
    }

    /// An insertion or deletion of lines, moved up (not before `from`) to where it is whole
    /// lines: a line typed after another belongs to that one, and the line below is left alone.
    fn as_lines(&self, old: &[char], (a, b, ins): Change, from: usize) -> Change {
        let typed = a == b;
        if !typed && !ins.is_empty() {
            return (a, b, ins);
        }
        let mut run: VecDeque<char> = if typed {
            ins.chars().collect()
        } else {
            old[a..b].iter().copied().collect()
        };
        if !run.contains(&'\n') {
            return (a, b, ins);
        }
        let done = |a: usize, run: VecDeque<char>| -> Change {
            if typed {
                (a, a, run.into_iter().collect())
            } else {
                (a, a + run.len(), String::new())
            }
        };
        let mut at = a;
        loop {
            let last = run[run.len() - 1];
            let whole = if typed {
                run[0] == '\n' && self.ends_at(at)
            } else {
                let to = at + run.len();
                (self.starts_at(at) && self.starts_at(to)) || (self.ends_at(at) && self.ends_at(to))
            };
            if whole {
                return done(at, run);
            }
            let top = typed && last == '\n' && self.starts_at(at);
            if at <= from || old[at - 1] != last {
                // The first line of the notes, or right after another change.
                return if top { done(at, run) } else { (a, b, ins) };
            }
            run.rotate_right(1);
            at -= 1;
        }
    }

    /// The look of text typed at `i` of paragraph `k`; `over`: in place of the character there.
    fn look(&self, k: usize, i: usize, over: bool) -> Look {
        let (p, part) = (&self.paras[k], self.part(k));
        if p.start == p.end {
            return (None, p.el.child("endParaRPr").map(run_look));
        }
        let before = (i > p.start).then(|| part.owner(i - 1)).flatten();
        let after = (i < p.end).then(|| part.owner(i)).flatten();
        let item = if over {
            after.or(before)
        } else {
            before.or(after)
        };
        let Some(item) = item else {
            return (None, None);
        };
        let (src, rpr) = look_of(&self.its, item);
        let link = |k: Option<usize>| {
            let rpr = self.its[k?].rpr.as_ref()?;
            rpr.els().find(|e| is_link(e)).map(|e| e.attrs.clone())
        };
        // Text typed at the end of a link, or right before one, is not part of it.
        let inside = (over && after.is_some()) || link(before) == link(after);
        match rpr {
            Some(r) if !inside && link(Some(item)).is_some() => (None, Some(unlinked(r))),
            rpr => (src, rpr),
        }
    }
}

/// A change that cuts none of the `fields`: it is moved off the field, or takes the whole of it.
fn uncut(fields: &[(usize, usize)], old: &[char], change: Change) -> Change {
    if let Ok(fit) = fit_fields(fields, old, change.clone()) {
        return fit;
    }
    let (a, b, ins) = change;
    let (mut from, mut to) = (a, b);
    for &(s, e) in fields {
        if s < a && a < e {
            from = s;
        }
        if s < b && b < e {
            to = e;
        }
    }
    let head: String = old[from..a].iter().collect();
    let tail: String = old[b..to].iter().collect();
    (from, to, format!("{head}{ins}{tail}"))
}

fn is_link(e: &El) -> bool {
    matches!(e.local(), "hlinkClick" | "hlinkMouseOver")
}

fn unlinked(mut rpr: El) -> El {
    rpr.children
        .retain(|n| !matches!(n, Node::El(e) if is_link(e)));
    rpr
}

/// Builds the new paragraphs from what is kept and what is typed.
struct Writer<'a> {
    notes: &'a Notes,
    /// Whether a change is in the paragraph.
    changed: Vec<bool>,
    out: Vec<El>,
    /// The paragraph being built, and the old one whose properties it takes.
    pieces: Vec<Piece>,
    of: Option<usize>,
    /// The properties of what was typed in it last.
    rpr: Option<El>,
}

impl<'a> Writer<'a> {
    fn new(notes: &'a Notes, changes: &[Change]) -> Self {
        let mut changed = vec![false; notes.paras.len()];
        for (a, b, ins) in changes {
            // Whole paragraphs deleted right before one do not change it.
            let above = ins.is_empty() && notes.starts_at(*a) && notes.starts_at(*b);
            let (first, last) = (notes.para_at(*a), notes.para_at(*b));
            changed[first..last].fill(true);
            changed[last] |= !above;
        }
        Self {
            notes,
            changed,
            out: Vec::new(),
            pieces: Vec::new(),
            of: None,
            rpr: None,
        }
    }

    fn write(mut self, changes: &[Change]) -> Vec<El> {
        let mut at = 0;
        for (a, b, ins) in changes {
            self.keep(at, *a, b > a);
            self.typed(*a, *b, ins);
            at = *b;
        }
        let end = self.notes.paras.last().map_or(0, |p| p.end);
        self.keep(at, end, true);
        self.close(self.notes.paras.len() - 1);
        self.out
    }

    /// The kept characters `[from, to)`, with the content without text at `to` when `last`.
    fn keep(&mut self, from: usize, to: usize, last: bool) {
        let notes = self.notes;
        for k in notes.para_at(from)..=notes.para_at(to) {
            let p = &notes.paras[k];
            let (lo, hi) = (from.max(p.start), to.min(p.end));
            if lo > hi {
                continue;
            }
            let ends = to > p.end;
            let alone = self.pieces.is_empty() && self.of.is_none();
            if ends && lo == p.start && alone && !self.changed[k] {
                // All of it stays, and nothing of another paragraph is before it.
                self.out.push(p.el.clone());
                self.rpr = None;
                continue;
            }
            let before = self.pieces.len();
            let part = notes.part(k);
            part.push_kept(&mut self.pieces, lo, hi, ends || last);
            if lo < hi || self.pieces.len() > before {
                self.of.get_or_insert(k);
            }
            if ends {
                self.close(k);
            }
        }
    }

    /// `ins` in place of the characters `[a, b)`. Lines typed over lines take their places.
    fn typed(&mut self, a: usize, b: usize, ins: &str) {
        let notes = self.notes;
        let (first, last) = (notes.para_at(a), notes.para_at(b));
        let over = b > a;
        let mut k = first;
        let mut look = notes.look(k, a, over);
        for (i, line) in ins.split('\n').enumerate() {
            if i > 0 {
                self.close(k);
                let next = (first + i).min(last);
                if next != k {
                    k = next;
                    look = notes.look(k, notes.paras[k].start, over);
                }
            }
            if i > 0 || !line.is_empty() {
                self.of.get_or_insert(k);
            }
            push_typed(&mut self.pieces, &look, line);
            self.rpr = look.1.clone();
        }
    }

    /// Ends the paragraph being built; without content it is the old paragraph `k`.
    fn close(&mut self, k: usize) {
        let k = self.of.take().unwrap_or(k);
        let notes = self.notes;
        let old = &notes.paras[k].el;
        let pieces = std::mem::take(&mut self.pieces);
        let rpr = self.rpr.take();
        if !self.changed[k] {
            self.out.push(old.clone());
            return;
        }
        let mut p = build_para(old, &pieces);
        // An empty line keeps the look of its text for what is typed there next.
        if let Some(r) = rpr.filter(|_| pieces.is_empty() && p.child("endParaRPr").is_none()) {
            let mut end = unlinked(r);
            end.name = "a:endParaRPr".into();
            p.children.push(Node::El(end));
        }
        self.out.push(p);
    }
}

#[cfg(test)]
#[path = "notes_edit_tests.rs"]
mod tests;
