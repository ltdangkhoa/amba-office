//! In-memory flow of a deck edit (`presentation_edit`): ops, template starts
//! ([`TemplateStart`]: slides kept from a company template or the bundled neutral one) and
//! decks built for measuring. Writing files (Doc-Ops revisions, locks) is the caller's part.

use std::path::{Path, PathBuf};

use super::pptx::apply::Inputs;
use super::pptx::ops::{apply_ops, DeckScope, Op, SlideStep};
use super::pptx::{media::MAX_IMAGE_BYTES, Deck};
use crate::opc::EResult;

/// Largest deck the engine opens.
pub const MAX_DECK_BYTES: u64 = 300 * 1024 * 1024;
/// Most image files one call may list in `media`.
pub const MAX_MEDIA_FILES: usize = 50;

/// Where a new deck starts: a company template / sample deck on disk, or the bundled
/// neutral template ([`super::pptx::neutral`]).
#[derive(Debug, Clone)]
pub enum DeckTemplate {
    /// A deck file on disk.
    File(PathBuf),
    /// The bundled neutral template.
    Neutral,
}

/// New deck from a template: the template's slides are removed except `keep_slides`
/// (1-based numbers in the template), masters, layouts, theme and notes master stay; then
/// the ops run on the result. The template itself is never written.
#[derive(Debug, Clone)]
pub struct TemplateStart {
    /// Where the deck starts.
    pub template: DeckTemplate,
    /// 1-based numbers of the template slides to keep (empty: none).
    pub keep_slides: Vec<usize>,
}

/// Result of an in-memory deck edit.
#[non_exhaustive]
pub struct DeckEdited {
    /// The edited package.
    pub bytes: Vec<u8>,
    /// What the batch declared it changes (input to [`crate::gate_pptx::verify_pptx_edit`]).
    pub scope: DeckScope,
    /// One message per applied step, in order.
    pub applied: Vec<String>,
    /// Slide count before the edit.
    pub slides_before: usize,
    /// Slide count after the edit.
    pub slides_after: usize,
}

/// Applies `ops` to a deck in memory (no verification). `to_presentation` converts a
/// template package to a presentation.
pub fn edit_pptx_bytes(
    input: &[u8],
    ops: &[Op],
    inputs: &Inputs,
    to_presentation: bool,
) -> EResult<DeckEdited> {
    edit_with(input, ops, inputs, to_presentation, |_| Ok(()))
}

/// [`edit_pptx_bytes`] with a hook after the ops; tests use it to make undeclared changes
/// and prove the gate rejects them.
pub fn edit_with(
    input: &[u8],
    ops: &[Op],
    inputs: &Inputs,
    to_presentation: bool,
    hook: impl FnOnce(&mut Deck) -> EResult<()>,
) -> EResult<DeckEdited> {
    edit_with_pre(input, None, ops, inputs, to_presentation, hook)
}

/// A deck built in memory (`keep`: the input is a template, its other slides removed
/// first), not verified or written: `pptx_write` measures its layout before the real write.
pub fn build_in_memory(
    input: &[u8],
    keep: Option<&[usize]>,
    ops: &[Op],
    media: &[(String, Vec<u8>)],
) -> EResult<DeckEdited> {
    edit_with_pre(
        input,
        keep,
        ops,
        &Inputs { media, limit: None },
        false,
        |_| Ok(()),
    )
}

#[cfg(test)]
pub(crate) fn edit_with_pre_for_tests(
    input: &[u8],
    keep: Option<&[usize]>,
    ops: &[Op],
) -> EResult<DeckEdited> {
    edit_with_pre(input, keep, ops, &Inputs::default(), false, |_| Ok(()))
}

/// `keep`: the input is a template whose slides other than these (1-based) are removed
/// before `ops` run (op numbers in errors stay the caller's).
pub fn edit_with_pre(
    input: &[u8],
    keep: Option<&[usize]>,
    ops: &[Op],
    inputs: &Inputs,
    to_presentation: bool,
    hook: impl FnOnce(&mut Deck) -> EResult<()>,
) -> EResult<DeckEdited> {
    let mut deck = Deck::open(input.to_vec())?;
    let slides_before = deck.slides()?.len();
    let mut scope = DeckScope::default();
    let mut applied = vec![];
    if let Some(keep) = keep {
        let all = deck.slides()?;
        if let Some(bad) = keep.iter().find(|k| **k == 0 || **k > all.len()) {
            return Err(format!(
                "keep_slides: the template has no slide {bad} (it has {})",
                all.len()
            ));
        }
        let gone: Vec<_> = all
            .into_iter()
            .filter(|s| !keep.contains(&s.number))
            .collect();
        if !gone.is_empty() {
            deck.delete_slides(&gone)
                .map_err(|e| format!("removing the template's slides: {e}"))?;
            scope
                .steps
                .extend(gone.iter().map(|s| SlideStep::Delete { id: s.id }));
            applied.push(format!("removed {} template slide(s)", gone.len()));
        }
    }
    let (more, msgs) = apply_ops(&mut deck, ops, inputs)?;
    scope.merge(more);
    applied.extend(msgs);
    if to_presentation && deck.convert_template_to_presentation()? {
        scope.converted_template = true;
        applied.push("template converted to a presentation".into());
    }
    hook(&mut deck)?;
    let slides_after = deck.slides()?.len();
    Ok(DeckEdited {
        bytes: deck.save()?,
        scope,
        applied,
        slides_before,
        slides_after,
    })
}

/// Lower-case file extension of `p` (empty when none).
pub fn ext(p: &Path) -> String {
    p.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Errors unless `p` ends in `.pptx`, `.pptm`, `.potx` or `.ppt` (a `.ppt` is only edited in place).
pub fn check_ext(p: &Path) -> EResult<()> {
    if !matches!(ext(p).as_str(), "pptx" | "pptm" | "potx" | "ppt") {
        return Err(format!(
            "{} is not a .pptx/.pptm/.potx/.ppt deck",
            p.display()
        ));
    }
    Ok(())
}

/// Reads the image files of `media` (at most [`MAX_MEDIA_FILES`], each at most 25 MiB);
/// keys use `/` separators.
pub fn read_media(paths: &[String]) -> EResult<Vec<(String, Vec<u8>)>> {
    if paths.len() > MAX_MEDIA_FILES {
        return Err(format!("at most {MAX_MEDIA_FILES} media files per call"));
    }
    let mut out = vec![];
    for p in paths {
        let meta = std::fs::metadata(p).map_err(|e| format!("media {p}: {e}"))?;
        if !meta.is_file() || meta.len() as usize > MAX_IMAGE_BYTES {
            return Err(format!(
                "media {p}: not a file or larger than {} MB",
                MAX_IMAGE_BYTES / 1024 / 1024
            ));
        }
        let bytes = std::fs::read(p).map_err(|e| format!("media {p}: {e}"))?;
        out.push((p.replace('\\', "/"), bytes));
    }
    Ok(out)
}

/// Reads the source deck ([`MAX_DECK_BYTES`] at most); the neutral template's file name
/// returns the bundled template.
pub fn read_source(src: &Path) -> EResult<Vec<u8>> {
    if src == Path::new(super::pptx::neutral::FILE_NAME) {
        return super::pptx::neutral::template_bytes();
    }
    let meta = std::fs::metadata(src).map_err(|e| format!("cannot read {}: {e}", src.display()))?;
    if meta.len() > MAX_DECK_BYTES {
        return Err(format!(
            "{} is larger than {} MB",
            src.display(),
            MAX_DECK_BYTES / 1024 / 1024
        ));
    }
    std::fs::read(src).map_err(|e| format!("cannot read {}: {e}", src.display()))
}

/// A `.ppt` edit saved back as `.ppt` (BIN7).
#[cfg(feature = "legacy")]
#[non_exhaustive]
pub struct EditedPpt {
    /// The saved `.ppt` bytes.
    pub bytes: Vec<u8>,
    /// The edited pptx twin and what the batch declared.
    pub twin: Vec<u8>,
    /// What the batch declared it changes.
    pub scope: DeckScope,
    /// What the save re-encoded.
    pub report: crate::ppt::SaveReport,
}

/// Runs a deck edit on a `.ppt`: converts it, lets `apply` edit the pptx twin (returning the
/// edited package and its scope), checks the twin with the pptx gate, writes the changes back
/// into the original binary ([`crate::ppt::save`]) and checks that with
/// [`crate::gate_bin::verify_ppt_save`]. `tamper` changes the saved binary first (gate tests).
/// Any refusal leaves nothing written.
#[cfg(feature = "legacy")]
pub fn edit_ppt_with(
    input: &[u8],
    apply: impl FnOnce(&[u8]) -> EResult<(Vec<u8>, DeckScope)>,
    tamper: impl FnOnce(&mut Vec<u8>),
) -> Result<EditedPpt, crate::ppt::SaveError> {
    use crate::ppt::SaveError;
    let base = crate::ppt::convert(input)?;
    let (twin, scope) = apply(&base.pptx).map_err(|e| SaveError::new("ppt_edit_failed", e))?;
    let gate = crate::gate_pptx::verify_pptx_edit(&base.pptx, &twin, &scope);
    if !gate.ok {
        return Err(SaveError::new("gate_rejected", gate.problems.join("; ")));
    }
    let mut saved = crate::ppt::save_with_base(input, &base, &twin)?;
    tamper(&mut saved.bytes);
    let bin = crate::gate_bin::verify_ppt_save(input, &base, &twin, &saved.bytes, &scope);
    if !bin.ok {
        return Err(SaveError::new("gate_bin_rejected", bin.problems.join("; ")));
    }
    Ok(EditedPpt {
        bytes: saved.bytes,
        twin,
        scope,
        report: saved.report,
    })
}

/// [`edit_ppt_with`] for a password-protected `.ppt` opened with `key`: the edit runs on the
/// plain deck through both gates, the saved deck is locked again with the same password and
/// method, and [`crate::gate_bin::verify_relock`] checks that the locked output opens with the
/// key back to exactly the saved deck. The plain deck is never returned.
#[cfg(feature = "legacy")]
pub fn edit_locked_ppt_with(
    input: &[u8],
    key: &crate::offcrypto::Key,
    apply: impl FnOnce(&[u8]) -> EResult<(Vec<u8>, DeckScope)>,
) -> Result<EditedPpt, crate::ppt::SaveError> {
    use crate::ppt::SaveError;
    let fail = |e: crate::offcrypto::CryptoError| SaveError::new(e.code(), e.to_string());
    let plain = crate::offcrypto::unlock_with(input, key).map_err(fail)?;
    let mut edited = edit_ppt_with(&plain, apply, |_| {})?;
    let locked = crate::offcrypto::relock(&edited.bytes, key).map_err(fail)?;
    let check = crate::gate_bin::verify_relock(&edited.bytes, &locked, key);
    if !check.ok {
        return Err(SaveError::new(
            "gate_bin_rejected",
            check.problems.join("; "),
        ));
    }
    edited.bytes = locked;
    Ok(edited)
}

/// Whether `p` is a PowerPoint 97-2003 `.ppt`.
pub fn is_ppt(p: &Path) -> bool {
    ext(p) == "ppt"
}
