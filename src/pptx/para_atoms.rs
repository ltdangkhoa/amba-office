//! Fields as atoms and paragraph joins in the owner's slide text edit (F-p-fix).
//!
//! # Fields
//! A field (`a:fld`: slide number, date) reads as the text the slide shows and is kept whole:
//! typing and paragraph breaks before or after it work, the field itself is never cut. A text
//! diff that lands inside a field's text (typing "2" before "20/11" diffs as an insertion after
//! the first "2") is slid to the field's edge when the same text results; an edit that would
//! still cut a field is refused ([`ParaRefusal::Field`]). Deleting a range that holds a whole
//! field removes the field.
//!
//! # Joins
//! [`join_paragraphs`] merges paragraph `para + 1` into `para` of the same text body (Backspace
//! at a paragraph's start, Delete at its end). The second paragraph's content moves over as it
//! is (runs keep their formatting, fields and line breaks move too); the joined paragraph keeps
//! the first one's `a:pPr` and `a:endParaRPr`. There is no paragraph after the last one, so a
//! join there is [`ParaRefusal::NotFound`] (the view does not ask for it).

use crate::verifier::xml::{El, Node};

use super::ops::DeckScope;
use super::para_edit::{
    cell_para, locate_at, text_body, text_body_mut, text_items, text_of, Item, ParaEdited,
    ParaError, ParaRefusal, Target,
};
use super::shapes::{at, at_mut, sp_tree, sp_tree_mut};
use super::timing::record_split;
use super::Deck;
use crate::docx::para_edit::text_diff;
use crate::text_changes::{text_changes, Change};

/// The `[start, end)` character spans of the non-empty fields among `its`.
pub(super) fn field_spans(its: &[Item]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut start = 0;
    for it in its {
        let n = it.chars();
        if it.field.is_some() && n > 0 {
            out.push((start, start + n));
        }
        start += n;
    }
    out
}

/// Whether replacing `[a, b)` keeps every field whole (outside the range, or inside it whole).
fn keeps_fields(spans: &[(usize, usize)], a: usize, b: usize) -> bool {
    spans.iter().all(|&(s, e)| {
        if a == b {
            !(s < a && a < e)
        } else {
            b <= s || a >= e || (a <= s && e <= b)
        }
    })
}

/// The diff `(a, b, ins)` of the characters `o` moved so that it cuts none of the fields at
/// `spans` (see the module docs).
pub(super) fn fit_fields(
    spans: &[(usize, usize)],
    o: &[char],
    (a, b, ins): Change,
) -> Result<Change, ParaRefusal> {
    if keeps_fields(spans, a, b) {
        return Ok((a, b, ins));
    }
    let i: Vec<char> = ins.chars().collect();
    // Only a pure insertion or a pure deletion has equivalent positions.
    if a != b && !i.is_empty() {
        return Err(ParaRefusal::Field);
    }
    // The changed run of characters: the inserted text, or the deleted one.
    let pure_del = a != b;
    for dir in [-1isize, 1] {
        let (mut a2, mut b2, mut run) = (
            a,
            b,
            if pure_del {
                o[a..b].to_vec()
            } else {
                i.clone()
            },
        );
        loop {
            let step = if dir < 0 {
                // Move left: the character before the range equals the run's last one.
                if a2 == 0 || o[a2 - 1] != *run.last().expect("run") {
                    break;
                }
                let c = run.pop().expect("run");
                run.insert(0, c);
                (a2 - 1, b2 - 1)
            } else {
                let end = if pure_del { b2 } else { a2 };
                if end >= o.len() || o[end] != run[0] {
                    break;
                }
                let c = run.remove(0);
                run.push(c);
                (a2 + 1, b2 + 1)
            };
            (a2, b2) = step;
            if keeps_fields(spans, a2, b2) {
                let ins = if pure_del {
                    String::new()
                } else {
                    run.iter().collect()
                };
                return Ok((a2, b2, ins));
            }
        }
    }
    Err(ParaRefusal::Field)
}

/// The changes that make `new` of `old`, the text of `its`: each cuts no field, and what lies
/// between two of them stays as it is. When a field stands in the way of one of several, all of
/// them are one change, as if the text from the first to the last was typed.
pub(super) fn changes_of(its: &[Item], old: &str, new: &str) -> Result<Vec<Change>, ParaRefusal> {
    let spans = field_spans(its);
    let chars: Vec<char> = old.chars().collect();
    let fit = |change: Change| fit_fields(&spans, &chars, change);
    let changes = text_changes(old, new, &spans);
    if changes.len() > 1 {
        if let Ok(moved) = changes.into_iter().map(&fit).collect::<Result<Vec<_>, _>>() {
            if moved.windows(2).all(|w| w[0].1 < w[1].0) {
                return Ok(moved);
            }
        }
    }
    Ok(vec![fit(text_diff(old, new))?])
}

/// Merges paragraph `t.para + 1` into `t.para` of the addressed text body (see the module
/// docs). `previous` is the first paragraph's text, `text` the joined text. Nothing is verified
/// or written; run the gate on the result.
pub fn join_paragraphs(input: &[u8], t: &Target) -> Result<ParaEdited, ParaError> {
    let mut deck = Deck::open(input.to_vec())?;
    let loc = locate_at(&mut deck, t)?;
    let root = &deck.doc(&loc.part)?.root;
    let el = at(sp_tree(root)?, &loc.path).ok_or(ParaRefusal::NotFound)?;
    let first = cell_para(el, t.cell, t.para).ok_or(ParaRefusal::NotFound)?;
    let second = cell_para(el, t.cell, t.para + 1).ok_or(ParaRefusal::NotFound)?;
    let read = |p: &El| {
        text_items(p, t.slide)
            .map(|i| text_of(&i))
            .unwrap_or_default()
    };
    let previous = read(first);
    let count = text_body(el, t.cell).map_or(0, |b| b.els().filter(|e| e.local() == "p").count());

    let mut joined = first.clone();
    let end = joined
        .children
        .iter()
        .position(|c| matches!(c, Node::El(e) if e.local() == "endParaRPr"));
    let moved: Vec<Node> = second
        .children
        .iter()
        .filter(|c| !matches!(c, Node::El(e) if matches!(e.local(), "pPr" | "endParaRPr")))
        .cloned()
        .collect();
    let at_end = end.unwrap_or(joined.children.len());
    joined.children.splice(at_end..at_end, moved);
    let text = read(&joined);

    let d = deck.doc(&loc.part)?;
    let el = at_mut(sp_tree_mut(&mut d.root)?, &loc.path).ok_or(ParaRefusal::NotFound)?;
    let tx = text_body_mut(el, t.cell).ok_or(ParaRefusal::NotFound)?;
    let idx: Vec<usize> = tx
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(c, Node::El(e) if e.local() == "p"))
        .map(|(i, _)| i)
        .skip(t.para)
        .take(2)
        .collect();
    let [i0, i1] = idx[..] else {
        return Err(ParaRefusal::NotFound.into());
    };
    tx.children.remove(i1);
    tx.children[i0] = Node::El(joined);
    deck.touch(&loc.part);
    let mut scope = DeckScope::default();
    scope.shape(loc.slide_id, loc.top_id);
    if t.cell.is_none() {
        let at = (loc.slide_id, loc.part.as_str());
        record_split(&mut deck, &mut scope, at, t.shape_id, (count, t.para, 1, 1))?;
    }
    Ok(ParaEdited {
        bytes: deck.save()?,
        scope,
        previous,
        text,
        paragraphs: 1,
    })
}
