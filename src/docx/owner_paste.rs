//! Pasting text of two or more lines into a body paragraph in the Word page view: the
//! first line joins the paragraph at the caret, every further line becomes a paragraph of its
//! own with the caret paragraph's properties (a list item stays in its list), and a selection is
//! replaced, as in Word. One owner edit, so one undo step.
//!
//! It is built from the engine's own steps on one open document: the selection's removal
//! ([`super::para_delete`]), the text edit of the whole pasted text into the caret paragraph
//! ([`super::para_edit`]), then one split per line break ([`super::para_split`]), last first, so
//! every run keeps its formatting and the second halves copy the paragraph properties. Pasted
//! runs may carry bold, italic and underline (rich text from the clipboard); nothing else is
//! taken from the source. Refused, with nothing changed, wherever typing is refused (fields,
//! note references, tracked text, content controls, a selection that is not one range of
//! sibling paragraphs) and over [`MAX_PASTE_LINES`] lines.

use serde::Deserialize;

use super::owner_format::{format_part, run_change, FormatChange, RunChange, Span};
use super::para_delete::range_edit;
use super::para_edit::{edit_text_in, paragraph_path_tracked, LayoutText, ParaError, ParaRefusal};
use super::para_split::{at_mut, done, split_in};
use super::Document;
use crate::edit_docx::DocEdited;

/// Most lines one paste may add.
pub const MAX_PASTE_LINES: usize = 200;

/// A piece of pasted text with the character formatting kept from the clipboard.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PasteRun {
    pub text: String,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
}

/// A done paste: the package for the gate and the paragraphs it left at the caret.
pub struct ParaPasted {
    pub edited: DocEdited,
    /// How many paragraphs the paste made (the lines).
    pub paragraphs: usize,
}

fn chars(s: &str, from: usize, to: usize) -> String {
    s.chars().skip(from).take(to.saturating_sub(from)).collect()
}

/// Replaces `span` (a caret when its ends are equal) of the document `input` with `lines`,
/// each a list of runs; at least two lines (a single line is a plain text edit). Characters a file
/// cannot hold are left out.
pub fn paste_paragraphs(
    input: &[u8],
    span: &Span,
    lines: &[Vec<PasteRun>],
) -> Result<ParaPasted, ParaError> {
    if lines.len() < 2 {
        return Err(ParaRefusal::Unsupported("paste-one-line").into());
    }
    if lines.len() > MAX_PASTE_LINES {
        return Err(ParaRefusal::Unsupported("paste-too-many-lines").into());
    }
    let run = |r: &PasteRun| PasteRun {
        text: crate::xml_chars::lines(&r.text).into_owned(),
        ..r.clone()
    };
    let lines: Vec<Vec<PasteRun>> = lines.iter().map(|l| l.iter().map(run).collect()).collect();
    let first = span.from;
    // Where the paste lands: the caret paragraph, its text and the part the paste replaces.
    let (mut doc, blocks_before, expected, head, tail) = if span.to == span.from {
        let mut doc = Document::open(input.to_vec())?;
        let blocks_before = doc.report_blocks()?;
        let (a, b) = (span.from_offset, span.to_offset);
        if a > b {
            return Err(ParaRefusal::BadText.into());
        }
        let text = span.from_text.clone();
        let len = text.chars().count();
        if b > len {
            return Err(ParaRefusal::BadText.into());
        }
        (
            doc,
            blocks_before,
            text.clone(),
            chars(&text, 0, a),
            chars(&text, b, len),
        )
    } else {
        // A selection across paragraphs is joined first (the paragraphs' marks go with it).
        let (doc, blocks_before, joined) = range_edit(
            input,
            span.from,
            &span.from_text,
            span.from_offset,
            span.to,
            &span.to_text,
            span.to_offset,
        )?;
        let head = chars(&joined, 0, span.from_offset);
        let tail = chars(&joined, span.from_offset, joined.chars().count());
        (doc, blocks_before, joined, head, tail)
    };
    let texts: Vec<String> = lines
        .iter()
        .map(|l| l.iter().map(|r| r.text.as_str()).collect())
        .collect();
    lines_in(&mut doc, first, expected, &head, &texts, &tail)?;
    // Rich runs: bold, italic and underline per run, on the paragraph its line ended up in.
    let mut start = head.chars().count();
    for (k, line) in lines.iter().enumerate() {
        let mut at = if k == 0 { start } else { 0 };
        for run in line {
            let n = run.text.chars().count();
            if n > 0 && (run.bold || run.italic || run.underline) {
                let change = FormatChange {
                    bold: run.bold.then_some(true),
                    italic: run.italic.then_some(true),
                    underline: run.underline.then_some(true),
                    ..Default::default()
                };
                format_run(
                    &mut doc,
                    first + k as u32,
                    at,
                    at + n,
                    &run_change(&change)?,
                )?;
            }
            at += n;
        }
        start = 0;
    }
    let mut edited = done(
        &mut doc,
        blocks_before,
        format!("pasted {} lines at paragraph {}", lines.len(), first + 1),
    )?;
    edited.bytes = doc.save()?;
    Ok(ParaPasted {
        edited,
        paragraphs: lines.len(),
    })
}

/// Writes the lines `texts` between `head` and `tail`, the parts of the text `current` of paragraph
/// `index` that stay: every line after the first is a paragraph of its own.
pub(super) fn lines_in(
    doc: &mut Document,
    index: u32,
    mut current: String,
    head: &str,
    texts: &[String],
    tail: &str,
) -> Result<(), ParaError> {
    // Where each line ends in the text the paragraph has before it is split.
    let mut ends = Vec::with_capacity(texts.len());
    let mut at = head.chars().count();
    for t in texts {
        at += t.chars().count();
        ends.push(at);
    }
    ends.pop();
    let whole = format!("{head}{}{tail}", texts.concat());
    if whole != current {
        edit_text_in(doc, index, &current, &whole, None)?;
        current = whole;
    }
    // One split per line break, last first: each one's first half keeps the earlier offsets.
    for &cut in ends.iter().rev() {
        let (_, kept, _) = split_in(doc, index, &current, cut)?;
        current = kept;
    }
    Ok(())
}

/// Formats characters `[a, b)` of paragraph `index` as the format bar does.
fn format_run(
    doc: &mut Document,
    index: u32,
    a: usize,
    b: usize,
    rc: &RunChange,
) -> Result<(), ParaError> {
    let (path, _) = paragraph_path_tracked(doc, index)?;
    let block = doc.block_mut(path[0])?;
    let p = at_mut(block, &path[1..])?;
    let (s, e) = LayoutText::of(p)
        .range(a, b)
        .ok_or(ParaRefusal::Unsupported("paste-range"))?;
    format_part(p, s, e, false, rc, None);
    Ok(())
}

#[cfg(test)]
#[path = "owner_paste_tests.rs"]
mod tests;
