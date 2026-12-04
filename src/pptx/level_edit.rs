//! Tab / Shift+Tab on a selection that spans several paragraphs of a slide: every selected
//! paragraph goes one level deeper (+1) or shallower (-1), bounded 0..=8, as one package (so
//! one owner revision and one undo step). Each paragraph takes the single-paragraph rule of
//! [`format_paragraph_at`] (`lvl` written, bullets follow the level's style); a paragraph already
//! at its bound is left alone, and nothing to change at all is a [`ParaRefusal::NoChange`].

use super::format_edit::{format_paragraph_at, read_format_at, FormatChange, Formatted, MAX_LEVEL};
use super::ops::DeckScope;
use super::para_edit::{ParaError, ParaRefusal, Target};

/// The paragraphs shifted by `delta` (+1 or -1): `targets` are `(shape id, paragraph index in
/// the shape)` of slide `slide` (1-based). Duplicates count once.
pub fn shift_levels(
    input: &[u8],
    slide: usize,
    targets: &[(u32, usize)],
    delta: i8,
) -> Result<Formatted, ParaError> {
    let ts: Vec<Target> = targets
        .iter()
        .map(|&(id, para)| Target::shape(slide, id, para))
        .collect();
    shift_levels_at(input, &ts, delta)
}

/// [`shift_levels`] over any [`Target`]s (a table cell's or a group child's paragraphs, by the
/// text body's own shape id). Duplicates count once; one package, so one revision.
pub fn shift_levels_at(
    input: &[u8],
    targets: &[Target],
    delta: i8,
) -> Result<Formatted, ParaError> {
    if delta != 1 && delta != -1 {
        return Err(ParaRefusal::BadFormat.into());
    }
    let mut seen: Vec<Target> = vec![];
    for t in targets {
        if !seen.contains(t) {
            seen.push(*t);
        }
    }
    let mut bytes = input.to_vec();
    let mut scope = DeckScope::default();
    let mut changed = false;
    for t in seen {
        let level = i16::from(read_format_at(&bytes, &t, 0, 0)?.level.unwrap_or(0));
        let next = (level + i16::from(delta)).clamp(0, i16::from(MAX_LEVEL));
        if next == level {
            continue;
        }
        let change = FormatChange {
            level: Some(next as u8),
            ..Default::default()
        };
        match format_paragraph_at(&bytes, &t, 0, 0, &change) {
            Ok(done) => {
                bytes = done.bytes;
                scope.merge(done.scope);
                changed = true;
            }
            Err(ParaError::Refused(ParaRefusal::NoChange)) => {}
            Err(e) => return Err(e),
        }
    }
    if !changed {
        return Err(ParaRefusal::NoChange.into());
    }
    Ok(Formatted { bytes, scope })
}

#[cfg(test)]
#[path = "level_edit_tests.rs"]
mod tests;
