//! In-memory flow of a document edit (`document_edit`): ops (tracked changes: also
//! untracked, for the accept-all check), template starts ([`DocTemplateStart`]: the company
//! template or the bundled neutral one) and [`render_docx_from_template`]. Writing files
//! (Doc-Ops revisions, locks) is the caller's part.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::docx::apply::ApplyOptions;
use super::docx::ops::{apply_ops, DocScope, Limit, Op};
use super::docx::{neutral, Document};
use super::gate_docx::{verify_docx_edit, REVISION_AUTHOR};
use super::pptx::media::MAX_IMAGE_BYTES;
use crate::opc::EResult;

/// Largest document the engine opens.
pub const MAX_DOC_BYTES: u64 = 200 * 1024 * 1024;
/// File extensions (lowercase, without the dot) the engine edits.
pub const DOC_EXTENSIONS: &[&str] = &["docx", "docm", "dotx"];
/// Largest number of media files (pictures) one edit may read.
pub const MAX_MEDIA_FILES: usize = 50;

/// Where a new document starts: a company template / sample document on disk, or the
/// bundled neutral template ([`neutral`]).
#[derive(Debug, Clone)]
pub enum DocTemplate {
    /// A `.docx`/`.dotx` on disk whose styles, sections and headers the new document keeps.
    File(PathBuf),
    /// The template bundled with the crate.
    Neutral,
}

/// New document from a template: the template's body is emptied (unless `keep_body`)
/// while styles, numbering, theme, settings, sections and headers/footers stay; then the
/// ops run on the result. The template itself is never written.
#[derive(Debug, Clone)]
pub struct DocTemplateStart {
    /// The template to start from.
    pub template: DocTemplate,
    /// Keep the template's body content instead of emptying it.
    pub keep_body: bool,
}

/// The result of an in-memory docx edit, ready for [`verify_docx_edit`].
#[non_exhaustive]
pub struct DocEdited {
    /// The edited package.
    pub bytes: Vec<u8>,
    /// With tracked changes: the same batch untracked (what "accept all" must give).
    pub untracked: Option<Vec<u8>>,
    /// What the batch declared it changes; the gate checks the output against it.
    pub scope: DocScope,
    /// One human-readable line per step applied, in order.
    pub applied: Vec<String>,
    /// Body content blocks (paragraphs and tables) before the edit.
    pub blocks_before: usize,
    /// Body content blocks after the edit.
    pub blocks_after: usize,
}

/// What happens before the ops: the template's body is emptied (`clear_body`).
#[derive(Clone, Copy, Default)]
pub struct Pre {
    /// Empty the body first (a new document from a template).
    pub clear_body: bool,
    /// Convert a template package (`.dotx`) to a document after the ops.
    pub to_document: bool,
}

fn now() -> String {
    chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

fn run_once(
    input: &[u8],
    pre: Pre,
    ops: &[Op],
    opts: &ApplyOptions,
    tracked_batch: bool,
    hook: impl FnOnce(&mut Document) -> EResult<()>,
) -> EResult<DocEdited> {
    let mut doc = Document::open(input.to_vec())?;
    doc.tracked_batch = tracked_batch;
    let blocks_before = doc.content_blocks()?;
    let mut first = vec![];
    if pre.clear_body {
        let n = doc.clear_body()?;
        first.push(format!("removed {n} template block(s)"));
    }
    let (mut scope, applied) = apply_ops(&mut doc, ops, opts)?;
    first.extend(applied);
    let mut applied = first;
    if pre.to_document && doc.convert_template_to_document()? {
        scope.converted_template = true;
        applied.push("template converted to a document".into());
    }
    hook(&mut doc)?;
    let blocks_after = doc.content_blocks()?;
    Ok(DocEdited {
        bytes: doc.save()?,
        untracked: None,
        scope,
        applied,
        blocks_before,
        blocks_after,
    })
}

/// Applies `ops` to a document in memory (no verification). `to_document` converts a
/// template package to a document.
pub fn edit_docx_bytes(
    input: &[u8],
    ops: &[Op],
    track_changes: bool,
    limit: Option<&Limit>,
    to_document: bool,
) -> EResult<DocEdited> {
    edit_with(input, ops, track_changes, limit, to_document, |_| Ok(()))
}

/// [`edit_docx_bytes`] with a caller-chosen revision author: `tracked_by: Some(author)`
/// writes tracked changes by `author` (checked with
/// [`check_author`](crate::gate_docx::check_author)), `None` edits untracked.
/// [`DocEdited::scope`] records the author, so [`verify_docx_edit`] accepts new revisions by
/// that author only.
pub fn edit_docx_bytes_as(
    input: &[u8],
    ops: &[Op],
    tracked_by: Option<&str>,
    limit: Option<&Limit>,
    to_document: bool,
) -> EResult<DocEdited> {
    let pre = Pre {
        clear_body: false,
        to_document,
    };
    edit_full_as(input, pre, ops, tracked_by, limit, Arc::default(), |_| {
        Ok(())
    })
}

/// [`edit_docx_bytes`] with a hook after the ops; tests use it to make undeclared changes
/// and prove the gate rejects them.
pub fn edit_with(
    input: &[u8],
    ops: &[Op],
    track_changes: bool,
    limit: Option<&Limit>,
    to_document: bool,
    hook: impl FnOnce(&mut Document) -> EResult<()>,
) -> EResult<DocEdited> {
    let pre = Pre {
        clear_body: false,
        to_document,
    };
    edit_full(input, pre, ops, track_changes, limit, Arc::default(), hook)
}

/// [`edit_with`] with every option: the pre-step, `media` (picture paths with their bytes,
/// as from [`read_media`]) for ops that insert images. With `track_changes`, also produces
/// [`DocEdited::untracked`]. Tracked changes are authored [`REVISION_AUTHOR`]; see
/// [`edit_full_as`] for another author.
pub fn edit_full(
    input: &[u8],
    pre: Pre,
    ops: &[Op],
    track_changes: bool,
    limit: Option<&Limit>,
    media: Arc<Vec<(String, Vec<u8>)>>,
    hook: impl FnOnce(&mut Document) -> EResult<()>,
) -> EResult<DocEdited> {
    let tracked_by = track_changes.then_some(REVISION_AUTHOR);
    edit_full_as(input, pre, ops, tracked_by, limit, media, hook)
}

/// [`edit_full`] with a caller-chosen revision author: `tracked_by: Some(author)` writes
/// tracked changes by `author` (checked with
/// [`check_author`](crate::gate_docx::check_author); an invalid author is an
/// error), `None` edits untracked.
pub fn edit_full_as(
    input: &[u8],
    pre: Pre,
    ops: &[Op],
    tracked_by: Option<&str>,
    limit: Option<&Limit>,
    media: Arc<Vec<(String, Vec<u8>)>>,
    hook: impl FnOnce(&mut Document) -> EResult<()>,
) -> EResult<DocEdited> {
    let track_changes = tracked_by.is_some();
    let opts = ApplyOptions {
        track_changes,
        author: tracked_by.unwrap_or(REVISION_AUTHOR).into(),
        date: now(),
        limit: limit.cloned(),
        media,
    };
    let mut edited = run_once(input, pre, ops, &opts, track_changes, hook)?;
    if track_changes {
        let plain = ApplyOptions {
            track_changes: false,
            ..opts
        };
        edited.untracked = Some(run_once(input, pre, ops, &plain, true, |_| Ok(()))?.bytes);
    }
    Ok(edited)
}

/// The lowercase extension of `p`, empty if it has none.
pub fn ext(p: &Path) -> String {
    p.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Errors unless `p` has one of [`DOC_EXTENSIONS`].
pub fn check_ext(p: &Path) -> EResult<()> {
    if !DOC_EXTENSIONS.contains(&ext(p).as_str()) {
        return Err(format!(
            "{} is not a .docx/.docm/.dotx document",
            p.display()
        ));
    }
    Ok(())
}

/// Reads picture files for an edit, keyed by their path with `/` separators. Errors on more
/// than [`MAX_MEDIA_FILES`] paths, a path that is not a file, or a file over the image size
/// limit.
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
        out.push((
            p.replace('\\', "/"),
            std::fs::read(p).map_err(|e| format!("media {p}: {e}"))?,
        ));
    }
    Ok(out)
}

/// Reads a source document (at most [`MAX_DOC_BYTES`]); the bundled neutral template's
/// file name reads the bundled bytes.
pub fn read_source(src: &Path) -> EResult<Vec<u8>> {
    if src == Path::new(neutral::FILE_NAME) {
        return neutral::template_bytes();
    }
    let meta = std::fs::metadata(src).map_err(|e| format!("cannot read {}: {e}", src.display()))?;
    if meta.len() > MAX_DOC_BYTES {
        return Err(format!(
            "{} is larger than {} MB",
            src.display(),
            MAX_DOC_BYTES / 1024 / 1024
        ));
    }
    std::fs::read(src).map_err(|e| format!("cannot read {}: {e}", src.display()))
}

/// A new document from a template, verified by the gate but not written (for writers that
/// already hold the output file's Doc-Ops lock). `dst` gives the output type.
pub fn render_docx_from_template(
    start: &DocTemplateStart,
    dst: &Path,
    ops: &[Op],
    media: &[String],
) -> EResult<Vec<u8>> {
    let src = match &start.template {
        DocTemplate::File(p) => p.clone(),
        DocTemplate::Neutral => PathBuf::from(neutral::FILE_NAME),
    };
    check_ext(&src)?;
    check_ext(dst)?;
    let input = read_source(&src)?;
    let pre = Pre {
        clear_body: !start.keep_body,
        to_document: ext(&src) == "dotx" && ext(dst) != "dotx",
    };
    let edited = edit_full(
        &input,
        pre,
        ops,
        false,
        None,
        Arc::new(read_media(media)?),
        |_| Ok(()),
    )?;
    let gate = verify_docx_edit(&input, &edited.bytes, &edited.scope, None);
    if !gate.ok {
        return Err(format!(
            "verification failed, nothing was written: {}",
            gate.problems.join("; ")
        ));
    }
    Ok(edited.bytes)
}

/// Whether `p` is a Word 97–2003 `.doc`.
pub fn is_doc(p: &Path) -> bool {
    ext(p) == "doc"
}

/// A `.doc` edit saved back as `.doc` (BIN11).
#[cfg(feature = "legacy")]
#[non_exhaustive]
pub struct EditedDoc {
    /// The saved `.doc` bytes.
    pub bytes: Vec<u8>,
    /// The edit as it ran on the converted docx twin.
    pub edited: DocEdited,
    /// What the save rewrote.
    pub report: crate::doc::SaveReport,
}

/// Runs a document edit on a `.doc`: converts it, lets `apply` edit the docx twin, checks the
/// twin with the docx gate, writes the change back into the original binary
/// ([`crate::doc::save_with_base`]) and checks that with [`crate::gate_bin::verify_doc_save`]. `tamper`
/// changes the saved binary first (gate tests). Any refusal leaves nothing written.
#[cfg(feature = "legacy")]
pub fn edit_doc_with(
    input: &[u8],
    apply: impl FnOnce(&[u8]) -> EResult<DocEdited>,
    tamper: impl FnOnce(&mut Vec<u8>),
) -> Result<EditedDoc, crate::doc::SaveError> {
    use crate::doc::SaveError;
    let base = crate::doc::convert(input)?;
    let edited = apply(&base.docx).map_err(|e| SaveError::new("doc_edit_failed", e))?;
    let gate = verify_docx_edit(
        &base.docx,
        &edited.bytes,
        &edited.scope,
        edited.untracked.as_deref(),
    );
    if !gate.ok {
        return Err(SaveError::new("gate_rejected", gate.problems.join("; ")));
    }
    if edited.scope.tracked {
        return Err(SaveError::new(
            "doc_revision_unsupported",
            "tracked changes cannot be saved into a .doc yet; save a .docx copy",
        ));
    }
    let mut saved = crate::doc::save_with_base(input, &base.docx, &edited.bytes)?;
    tamper(&mut saved.bytes);
    if !saved.report.unchanged {
        let bin = crate::gate_bin::verify_doc_save(input, &edited.bytes, &saved.bytes);
        if !bin.ok {
            return Err(SaveError::new("gate_bin_rejected", bin.problems.join("; ")));
        }
    }
    Ok(EditedDoc {
        bytes: saved.bytes,
        edited,
        report: saved.report,
    })
}

/// [`edit_doc_with`] for a password-protected `.doc` opened with `key`: the edit runs on the
/// plain document through both gates, the saved document is locked again with the same
/// password and method, and [`crate::gate_bin::verify_relock`] checks that the locked output
/// opens with the key back to exactly the saved document. The plain document is never returned.
#[cfg(feature = "legacy")]
pub fn edit_locked_doc_with(
    input: &[u8],
    key: &crate::offcrypto::Key,
    apply: impl FnOnce(&[u8]) -> EResult<DocEdited>,
) -> Result<EditedDoc, crate::doc::SaveError> {
    use crate::doc::SaveError;
    let fail = |e: crate::offcrypto::CryptoError| SaveError::new(e.code(), e.to_string());
    let plain = crate::offcrypto::unlock_with(input, key).map_err(fail)?;
    let mut edited = edit_doc_with(&plain, apply, |_| {})?;
    if edited.report.unchanged {
        edited.bytes = input.to_vec();
        return Ok(edited);
    }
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
