//! What an edit of text would write, for a few paragraphs that are kept out of their document.
//!
//! While someone types, the page wants the lines of the paragraph before the file has the text.
//! [`Held`] keeps the paragraphs' elements and applies to a copy of them what the writing edits do,
//! by the same functions: joins ([`super::para_split`]), the new text ([`super::para_edit`]), the
//! run format that waits for typed text ([`super::owner_format`]), splits and removed breaks
//! ([`super::para_delete`]). So each run has the
//! format it will have in the file, and what the edits refuse is refused here.

use crate::verifier::xml::{El, Node};

use super::owner_format::{format_runs_in, FormatChange};
use super::para_delete::{break_edit, check_between};
use super::para_edit::{
    boundaries, check_in, edit_span_in, edit_text_in, paragraph_path_tracked, ParaError,
    ParaRefusal,
};
use super::para_pictures::PIC_CH;
use super::para_split::{has_sect, merge_in, split_in};
use super::{nth_el, Document};
use crate::docx_layout::styles::StyleSheet;

/// Paragraphs that stand one after the other in one container, out of their document.
#[derive(Clone, Debug)]
pub(crate) struct Held {
    /// Each paragraph, inside a `w:ins` when a tracked insertion of whole paragraphs holds it.
    blocks: Vec<El>,
}

/// New texts for some of the paragraphs.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Typing<'a> {
    /// The first one, as [`Held`] counts.
    pub first: usize,
    /// The texts now of the paragraphs that are replaced, as the page has them.
    pub expected: &'a [String],
    /// The texts of the paragraphs in their place.
    pub texts: &'a [String],
    /// The caret after what was typed: a paragraph of `texts` and an offset.
    pub caret: Option<(usize, usize)>,
    /// Where in the first of `expected` the text that went began, when somebody typed over a selection.
    pub cut: Option<usize>,
    /// A run format for characters `[from, to)` of a paragraph of `texts`.
    pub format: Option<(usize, usize, usize, &'a FormatChange)>,
    /// The page and column breaks that go first: a paragraph of `expected`, the offset in its text,
    /// and whether the paragraph goes too.
    pub breaks: &'a [(usize, usize, bool)],
}

fn chars(s: &str) -> usize {
    s.chars().count()
}

impl Held {
    /// Paragraphs `first..first + count` of `doc`, in the scope it has.
    pub(crate) fn take(doc: &mut Document, first: u32, count: usize) -> Result<Held, ParaError> {
        Held::of(doc, first..first + count as u32)
    }

    /// Paragraphs `first` and `last` of `doc`, for text typed over a range that reaches from one to
    /// the other. Refused when something between them may not go.
    pub(crate) fn take_ends(doc: &mut Document, first: u32, last: u32) -> Result<Held, ParaError> {
        check_between(doc, first, last)?;
        Held::of(doc, [first, last].into_iter())
    }

    fn of(doc: &mut Document, which: impl Iterator<Item = u32>) -> Result<Held, ParaError> {
        let mut blocks = Vec::new();
        for i in which {
            let (path, wrapped) = paragraph_path_tracked(doc, i)?;
            let block = doc.block(path[0])?;
            let mut at = path[1..].iter();
            let p = at.try_fold(block, |e, &i| nth_el(e, i));
            let p = p.ok_or("paragraph path")?.clone();
            blocks.push(match wrapped {
                true => El::new("w:ins").with_child(p),
                false => p,
            });
        }
        Ok(Held { blocks })
    }

    pub(crate) fn len(&self) -> usize {
        self.blocks.len()
    }

    /// The paragraphs as the content of one element.
    pub(crate) fn body(&self) -> El {
        let mut body = El::new("w:body");
        body.children = self.blocks.iter().cloned().map(Node::El).collect();
        body
    }

    /// The paragraphs as they will be once `t` is written. `sheet` are the document's styles.
    pub(crate) fn typed(&self, t: &Typing<'_>, sheet: &mut StyleSheet) -> Result<Held, ParaError> {
        let (n, m) = (t.expected.len(), t.texts.len());
        if n == 0 || m == 0 || self.blocks.len() < t.first + n {
            return Err("no paragraph".into());
        }
        let mut doc = Document::of_blocks(self.blocks.clone())?;
        let at = t.first as u32;
        let mut expected: Vec<&str> = t.expected.iter().map(String::as_str).collect();
        // The last one first: a paragraph that goes moves the ones after it only.
        let mut breaks = t.breaks.to_vec();
        breaks.sort_unstable();
        for &(k, offset, drop) in breaks.iter().rev() {
            let text = *expected.get(k).ok_or("no paragraph")?;
            break_edit(&mut doc, at + k as u32, text, offset, drop)?;
            if drop {
                expected.remove(k);
            }
        }
        let (first, others) = expected.split_first().ok_or("no paragraph")?;
        for k in 0..others.len() {
            if has_sect(doc.block(t.first + k)?) {
                // Two sections would become one: the lines get the page of the other one.
                return Err(ParaRefusal::Section.into());
            }
        }
        let mut old = first.to_string();
        for next in others {
            merge_in(&mut doc, at, &old, next)?;
            old.push_str(next);
        }
        let new = t.texts.concat();
        let before = |k: usize| t.texts.iter().take(k).map(|s| chars(s)).sum::<usize>();
        let caret = t.caret.map(|(k, o)| before(k) + o);
        if new != old {
            match caret.filter(|_| !others.is_empty()) {
                Some(caret) => {
                    let cut = t.cut.unwrap_or(usize::MAX);
                    type_over_range(&mut doc, at, &old, &new, (caret, cut))?
                }
                None => {
                    edit_text_in(&mut doc, at, &old, &new, caret)?;
                }
            }
        }
        if let Some((k, from, to, change)) = t.format {
            let span = (before(k) + from, before(k) + to);
            format_runs_in(&mut doc, sheet, at, &new, span, change)?;
        }
        let mut rest = new;
        for (k, text) in t.texts[..m - 1].iter().enumerate() {
            let (_, _, second) = split_in(&mut doc, at + k as u32, &rest, chars(text))?;
            rest = second;
        }
        let blocks: Vec<El> = doc.body()?.els().cloned().collect();
        match blocks.len() == self.blocks.len() - n + m {
            true => Ok(Held { blocks }),
            false => Err("typed paragraphs".into()),
        }
    }
}

/// Paragraph `index` had the text `old`, joined from several, and gets `new` with the caret at
/// `caret`. The page writes this in two steps: it removes the selected text, and types at the
/// caret. So typed text has the format of the character before it, not of the text that went.
/// `cut` is where the selection began: a typed letter can be the first one of the text that went.
fn type_over_range(
    doc: &mut Document,
    index: u32,
    old: &str,
    new: &str,
    (caret, cut_at): (usize, usize),
) -> Result<(), ParaError> {
    let (o, n): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let (cuts, new_cuts) = (boundaries(old), boundaries(new));
    let cut = |b: usize| cuts.binary_search(&b).is_ok();
    // Behind the caret is what stood behind the selection.
    let to = n
        .len()
        .checked_sub(caret)
        .and_then(|l| o.len().checked_sub(l));
    let to = to.filter(|&to| o[to..] == n[caret..] && cut(to));
    let Some(to) = to else {
        edit_text_in(doc, index, old, new, Some(caret))?;
        return Ok(());
    };
    let same = o.iter().zip(&n).take_while(|(a, b)| a == b).count();
    let mut from = same.min(caret).min(to).min(cut_at);
    while !(cut(from) && new_cuts.binary_search(&from).is_ok()) {
        from -= 1;
    }
    let left: String = o[..from].iter().chain(&o[to..]).collect();
    if from < to {
        let info = check_in(doc, index, old)?;
        let holds = |parts: &[(usize, usize)]| parts.iter().any(|&(s, e)| s < to && e > from);
        if holds(&info.fields) {
            return Err(ParaRefusal::Field.into());
        }
        if holds(&info.links) {
            return Err(ParaRefusal::Link.into());
        }
        if o[from..to].contains(&PIC_CH) {
            return Err(ParaRefusal::Object.into());
        }
        edit_span_in(doc, index, old, &left, None, Some((from, to)))?;
    }
    if from < caret {
        edit_text_in(doc, index, &left, new, Some(caret))?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "para_typed_tests.rs"]
mod tests;
