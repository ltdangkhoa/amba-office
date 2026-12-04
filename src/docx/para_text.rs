//! A paragraph's text as the page layout reads it, mapped onto its runs' text: what the
//! owner's edits ([`super::para_edit`]) compare the viewer's text with and place their
//! changes by.

use crate::verifier::xml::El;

use super::text::segments;

/// `w:br w:type="page"` or `"column"`: no text for the layout (a line break is `\n`).
fn is_page_or_column_break(br: &El) -> bool {
    br.local() == "br"
        && br.attrs.iter().any(|(k, v)| {
            crate::verifier::xml::local(k) == "type" && matches!(v.as_str(), "page" | "column")
        })
}

/// Whether a run's own properties hide it (`w:vanish`, not switched off).
fn vanished(r: &El) -> bool {
    r.child("rPr")
        .and_then(|x| x.child("vanish"))
        .is_some_and(|v| {
            !v.attrs.iter().any(|(k, val)| {
                crate::verifier::xml::local(k) == "val"
                    && matches!(val.as_str(), "0" | "false" | "off")
            })
        })
}

/// A paragraph's text as the layout reads it, mapped onto its runs' text ([`segments`], where
/// a page or column break is one character): the layout's characters and where each sits in
/// the runs' text, and where the breaks are. A line break reads as `\n`; text the layout
/// does not show (a field's instruction, a run hidden by its own `w:vanish`) is skipped.
/// The layout reads NFC: a letter and its combining marks in the file are one layout
/// character covering several run characters, so an edit leaves the text beside it as it is.
pub(super) struct LayoutText {
    pub text: String,
    /// Run-text index where each layout character starts.
    pos: Vec<usize>,
    /// Run-text index after each layout character.
    end: Vec<usize>,
    /// Run-text indexes of the page and column breaks.
    breaks: Vec<usize>,
    /// Run-text indexes of the hidden characters.
    hidden: Vec<usize>,
    /// Length of the runs' text.
    pub run_len: usize,
}

impl LayoutText {
    pub fn of(p: &El) -> LayoutText {
        let (mut chars, segs) = segments(p);
        let mut skip = vec![false; chars.len()];
        let mut breaks = Vec::new();
        for &k in &super::para_atoms::atoms(p).hidden {
            if let Some(s) = skip.get_mut(k) {
                *s = true;
            }
        }
        for s in &segs {
            let run = super::text::path_ref(p, &s.path).children.get(s.run);
            let Some(crate::verifier::xml::Node::El(r)) = run else {
                continue;
            };
            if vanished(r) {
                skip[s.start..s.start + s.len]
                    .iter_mut()
                    .for_each(|x| *x = true);
                continue;
            }
            if s.is_text || s.len != 1 {
                continue;
            }
            if let Some(crate::verifier::xml::Node::El(x)) = r.children.get(s.item) {
                if is_page_or_column_break(x) {
                    skip[s.start] = true;
                    breaks.push(s.start);
                } else if x.local() == "br" {
                    chars[s.start] = '\n';
                }
            }
        }
        let shown: Vec<usize> = (0..chars.len()).filter(|&i| !skip[i]).collect();
        let (text, pos, end) = compose(&chars, &shown);
        let hidden = (0..chars.len())
            .filter(|&i| skip[i] && !breaks.contains(&i))
            .collect();
        LayoutText {
            text,
            pos,
            end,
            breaks,
            hidden,
            run_len: chars.len(),
        }
    }

    /// Layout boundary of run-text index `r` (layout characters before it).
    pub fn layout_of(&self, r: usize) -> usize {
        self.pos.partition_point(|&i| i < r)
    }

    /// Whether run-text range `[s, e)` holds text the layout does not show.
    pub fn hides(&self, s: usize, e: usize) -> bool {
        self.hidden.iter().any(|&k| k >= s && k < e)
    }

    /// Run-text index of layout boundary `a` for an insertion or a split: right after the
    /// character before it, so text typed at the end of a column stays before its break.
    pub fn at(&self, a: usize) -> usize {
        if a == 0 {
            0
        } else {
            self.end.get(a - 1).copied().unwrap_or(self.run_len)
        }
    }

    /// Run-text range of layout characters `[a, b)` (`a < b`); None when it holds a break.
    pub fn range(&self, a: usize, b: usize) -> Option<(usize, usize)> {
        let (s, e) = (*self.pos.get(a)?, *self.end.get(b - 1)?);
        (!self.breaks.iter().any(|&k| k >= s && k < e)).then_some((s, e))
    }

    /// Run-text range of layout characters `[a, b)` (`a <= b`), breaks inside included
    /// (TASK-862: formatting covers them).
    pub fn bounds(&self, a: usize, b: usize) -> (usize, usize) {
        let s = self.pos.get(a).copied().unwrap_or(self.run_len);
        (s, self.at(b).max(s))
    }

    /// Run-text index of layout character `i`.
    pub fn char_at(&self, i: usize) -> Option<usize> {
        self.pos.get(i).copied()
    }

    /// Layout boundary of each page or column break (characters of `text` before it).
    pub fn break_offsets(&self) -> Vec<usize> {
        self.breaks
            .iter()
            .map(|&k| self.pos.partition_point(|&i| i < k))
            .collect()
    }

    /// Run-text index of the break at layout boundary `at` (the last one there).
    pub fn break_at(&self, at: usize) -> Option<usize> {
        self.breaks
            .iter()
            .rev()
            .copied()
            .find(|&k| self.pos.partition_point(|&i| i < k) == at)
    }
}

/// The shown characters of the runs' text (`shown`: their run-text indexes) as NFC, with each
/// resulting character's run-text start and end. A letter with its combining marks is one
/// chunk; a chunk that recomposes to one character maps to the whole run range, any other
/// keeps its characters one to one.
fn compose(chars: &[char], shown: &[usize]) -> (String, Vec<usize>, Vec<usize>) {
    use unicode_normalization::{
        char::canonical_combining_class, char::compose, UnicodeNormalization,
    };
    let mut chunks: Vec<&[usize]> = Vec::new();
    let mut from = 0;
    for k in 1..=shown.len() {
        let starts = k < shown.len() && {
            let (prev, c) = (chars[shown[k - 1]], chars[shown[k]]);
            canonical_combining_class(c) == 0 && compose(prev, c).is_none()
        };
        if k == shown.len() || starts {
            chunks.push(&shown[from..k]);
            from = k;
        }
    }
    let (mut text, mut pos, mut end) = (String::new(), Vec::new(), Vec::new());
    for chunk in chunks {
        let out: Vec<char> = chunk.iter().map(|&i| chars[i]).nfc().collect();
        for (j, c) in out.iter().enumerate() {
            let (first, last) = if out.len() == 1 {
                (chunk[0], chunk[chunk.len() - 1])
            } else {
                let i = chunk[j.min(chunk.len() - 1)];
                (i, i)
            };
            text.push(*c);
            pos.push(first);
            end.push(last + 1);
        }
    }
    (text, pos, end)
}
