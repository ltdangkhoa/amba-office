//! New text for several paragraphs in one edit of the package, such as the cells of a table that
//! were filled one after the other.
//!
//! Each text is written with the rules of a single one: the part that differs, by the light text
//! edit ([`super::para_edit`]). A line break in that part begins a new paragraph, as in lines that
//! are pasted ([`super::owner_paste`]); one that stood there before stays a line break. Either all
//! texts are written or none, and the first that cannot be is named.

use std::collections::BTreeMap;
use std::fmt;

use super::owner_paste::{lines_in, MAX_PASTE_LINES};
use super::para_edit::{edit_text_in, text_diff, text_diff_at, ParaError, ParaRefusal};
use super::Document;
use crate::edit_docx::DocEdited;
use crate::xml_chars::{lines, lines_at};

/// Most texts one edit writes.
pub const MAX_TEXTS: usize = 5_000;

/// The new text of one paragraph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParaText<'a> {
    /// The paragraph, by the page layout's index in the package as it is before the edit.
    pub index: u32,
    /// Its text as the caller read it.
    pub expected: &'a str,
    /// Its new text.
    pub text: &'a str,
    /// The caret in the new text, as for [`super::para_edit::edit_paragraph_text_at`].
    pub caret: Option<usize>,
}

/// The first text that cannot be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaceRefused {
    /// Its place in the list.
    pub place: usize,
    /// The paragraph it names.
    pub index: u32,
    pub refusal: ParaRefusal,
}

impl PlaceRefused {
    /// The paragraph is there and has another text than the caller read.
    pub fn is_changed(&self) -> bool {
        self.refusal.detail() == Some("text-mismatch")
    }
}

/// What became of the texts.
pub enum TextsEdited {
    /// The package with `written` new texts, ready for the gate. The others stood there already.
    Written {
        edited: Box<DocEdited>,
        written: usize,
    },
    /// Every text stood there already.
    Unchanged,
    /// Nothing is changed.
    Refused(PlaceRefused),
}

impl fmt::Debug for TextsEdited {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Written { written, .. } => write!(f, "Written({written})"),
            Self::Unchanged => f.write_str("Unchanged"),
            Self::Refused(r) => write!(f, "Refused({r:?})"),
        }
    }
}

/// Writes `texts`. A paragraph named twice is refused; one that has its new text already, whatever
/// it was read as, is left as it is.
pub fn edit_texts(input: &[u8], texts: &[ParaText<'_>]) -> Result<TextsEdited, ParaError> {
    if texts.len() > MAX_TEXTS {
        return Err(ParaRefusal::Unsupported("too-many-texts").into());
    }
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let mut written = 0;
    // The paragraphs each paragraph written so far has become, less one.
    let mut added: BTreeMap<u32, u32> = BTreeMap::new();
    for (place, t) in texts.iter().enumerate() {
        let done = if added.contains_key(&t.index) {
            Err(ParaRefusal::Unsupported("named-twice").into())
        } else {
            let before: u32 = added.range(..t.index).map(|(_, n)| n).sum();
            write_text(&mut doc, t.index.saturating_add(before), t)
        };
        match done {
            Ok(n) => {
                written += usize::from(n.is_some());
                added.insert(t.index, n.unwrap_or(0));
            }
            // The refused edit may have begun: the open document is dropped.
            Err(ParaError::Refused(refusal)) => {
                return Ok(TextsEdited::Refused(PlaceRefused {
                    place,
                    index: t.index,
                    refusal,
                }))
            }
            Err(e) => return Err(e),
        }
    }
    if written == 0 {
        return Ok(TextsEdited::Unchanged);
    }
    let scope = doc.declared_scope();
    let blocks_after = doc.report_blocks()?;
    let edited = DocEdited {
        bytes: doc.save()?,
        untracked: None,
        scope,
        applied: vec![format!("edited the text of {written} paragraph(s)")],
        blocks_before,
        blocks_after,
    };
    Ok(TextsEdited::Written {
        edited: Box::new(edited),
        written,
    })
}

/// Writes `t` into paragraph `index`: the paragraphs that were added, `None` when its text stood
/// there already.
fn write_text(doc: &mut Document, index: u32, t: &ParaText<'_>) -> Result<Option<u32>, ParaError> {
    let (a, b, new) = match t.caret {
        Some(c) => text_diff_at(t.expected, t.text, c),
        None => text_diff(t.expected, t.text),
    };
    if new.contains('\n') {
        let parts: Vec<String> = new.split('\n').map(|l| lines(l).into_owned()).collect();
        if parts.len() > MAX_PASTE_LINES {
            return Err(ParaRefusal::Unsupported("paste-too-many-lines").into());
        }
        let head: String = t.expected.chars().take(a).collect();
        let tail: String = t.expected.chars().skip(b).collect();
        lines_in(doc, index, t.expected.to_string(), &head, &parts, &tail)?;
        return Ok(Some(parts.len() as u32 - 1));
    }
    let caret = t.caret.map(|c| lines_at(t.text, c));
    let (expected, text) = (lines(t.expected), lines(t.text));
    match edit_text_in(doc, index, &expected, &text, caret) {
        Ok(_) => Ok(Some(0)),
        Err(ParaError::Refused(ParaRefusal::NoChange)) => Ok(None),
        // Another text than it was read as. It may be the new one.
        Err(ParaError::Refused(ParaRefusal::Unsupported("text-mismatch")))
            if matches!(
                edit_text_in(doc, index, &text, &text, None),
                Err(ParaError::Refused(ParaRefusal::NoChange))
            ) =>
        {
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
#[path = "para_texts_tests.rs"]
mod tests;
