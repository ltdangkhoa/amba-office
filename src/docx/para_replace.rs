//! Replace in the Word page view (WR1): the find bar's matches written as ONE edit of the
//! package, so the owner revision is one and one undo takes every replacement back.
//!
//! The viewer sends, per paragraph, the text it read and the matches as character ranges of
//! that text. Each match goes through the light text edit ([`super::para_edit`]) on its own,
//! from the paragraph's last match to its first, so the text between two matches keeps its
//! runs: a match inside one run takes that run's formatting, one across runs takes the format
//! of its first character. A match the text edit refuses (a tracked change, a field, a
//! hyperlink, a note reference) is skipped and counted, its paragraph left exactly as it was;
//! a match holding a picture or a note reference is never sent to the edit at all.

use super::para_edit::{edit_span_in, paragraph_path_tracked, ParaError, ParaRefusal};
use super::para_notes::NOTE_CH;
use super::para_pictures::PIC_CH;
use super::Document;
use crate::edit_docx::DocEdited;

/// Most matches one replace writes.
pub const MAX_MATCHES: usize = 5_000;

/// One paragraph's matches: layout index, the text the viewer read, `[start, end)` character
/// ranges of that text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParaMatches {
    pub index: u32,
    pub expected: String,
    pub ranges: Vec<(usize, usize)>,
}

/// What a replace did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReplaceCounts {
    pub replaced: usize,
    /// Matches inside tracked changes, left as they are (the typing rule).
    pub skipped_tracked: usize,
    /// Matches the text edit refuses for another reason (field, hyperlink, note, picture).
    pub skipped_other: usize,
}

/// The package with every match replaced by `with` (without the characters a file cannot hold),
/// ready for the gate, and the counts.
/// `Ok((None, counts))` when nothing could be replaced (nothing to write).
pub fn replace_matches(
    input: &[u8],
    paras: &[ParaMatches],
    with: &str,
) -> Result<(Option<DocEdited>, ReplaceCounts), ParaError> {
    let with = &*crate::xml_chars::clean(with);
    if with.contains(['\n', '\r', NOTE_CH, PIC_CH]) {
        return Err(ParaRefusal::BadText.into());
    }
    if paras.iter().map(|p| p.ranges.len()).sum::<usize>() > MAX_MATCHES {
        return Err(ParaRefusal::Unsupported("too-many-matches").into());
    }
    let mut doc = Document::open(input.to_vec())?;
    let blocks_before = doc.report_blocks()?;
    let mut counts = ReplaceCounts::default();
    let mut touched = Vec::new();
    for p in paras {
        let n = replace_in_paragraph(&mut doc, p, with, &mut counts)?;
        if n > 0 {
            touched.push(p.index + 1);
        }
    }
    if counts.replaced == 0 {
        return Ok((None, counts));
    }
    let scope = doc.declared_scope();
    let blocks_after = doc.report_blocks()?;
    let edited = DocEdited {
        bytes: doc.save()?,
        untracked: None,
        scope,
        applied: vec![format!(
            "replaced {} match(es) in {} paragraph(s)",
            counts.replaced,
            touched.len()
        )],
        blocks_before,
        blocks_after,
    };
    Ok((Some(edited), counts))
}

/// Replaces `p`'s matches, last first; the number replaced.
fn replace_in_paragraph(
    doc: &mut Document,
    p: &ParaMatches,
    with: &str,
    counts: &mut ReplaceCounts,
) -> Result<usize, ParaError> {
    let mut ranges = p.ranges.clone();
    ranges.sort_unstable();
    ranges.dedup();
    let mut text: Vec<char> = p.expected.chars().collect();
    let mut done = 0;
    let mut last_start = usize::MAX;
    for (i, &(s, e)) in ranges.iter().enumerate().rev() {
        // Out of the text, empty, overlapping the match after it, or over a picture or note.
        if s >= e
            || e > text.len()
            || e > last_start
            || text[s..e].iter().any(|&c| c == PIC_CH || c == NOTE_CH)
        {
            counts.skipped_other += 1;
            continue;
        }
        last_start = s;
        let mut next: Vec<char> = text[..s].to_vec();
        next.extend(with.chars());
        next.extend_from_slice(&text[e..]);
        let (old, new): (String, String) = (text.iter().collect(), next.iter().collect());
        let caret = s + with.chars().count();
        let block = match paragraph_path_tracked(doc, p.index) {
            Ok((path, _)) => path[0],
            Err(ParaError::Refused(r)) => {
                count_refusal(counts, r, i + 1);
                return Ok(done);
            }
            Err(f) => return Err(f),
        };
        // A refused edit may have changed the paragraph before it found out: put it back.
        let saved = doc.block(block)?.clone();
        match edit_span_in(doc, p.index, &old, &new, Some(caret), Some((s, e))) {
            Ok(_) => {
                text = next;
                done += 1;
                counts.replaced += 1;
            }
            Err(ParaError::Refused(ParaRefusal::NoChange)) => {}
            Err(ParaError::Refused(r)) => {
                *doc.block_mut(block)? = saved;
                count_refusal(counts, r, 1);
            }
            Err(f) => return Err(f),
        }
    }
    Ok(done)
}

fn count_refusal(counts: &mut ReplaceCounts, r: ParaRefusal, n: usize) {
    if matches!(r, ParaRefusal::Tracked | ParaRefusal::TrackedInside) {
        counts.skipped_tracked += n;
    } else {
        counts.skipped_other += n;
    }
}

#[cfg(test)]
#[path = "para_replace_tests.rs"]
mod tests;
