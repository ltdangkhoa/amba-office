//! Edits of text documents: [`Session::edit_document`] and [`Session::write_document_from`].
//!
//! The edit itself is the caller's: it gets a `.docx` package and gives back an edited one with
//! what it declares to have changed. The session checks the result against that, saves it in the
//! file's own format and writes it like every other file.

use std::path::Path;

use amba_office::activity::{applied_docx, resolve_docx, TargetSet};
use amba_office::docx::ops::DocScope;
use amba_office::edit_docx::{ext, is_doc, DocEdited};
use amba_office::gate::GateReport;
use amba_office::gate_docx::verify_docx_edit;

use crate::error::read_error;
use crate::held::there;
use crate::older::doc::{self, SaveError};
use crate::older::gate_bin::{verify_doc_save, verify_relock};
use crate::older::offcrypto;
use crate::session::version_of;
use crate::write::{check_base, port, Made, Writing};
use crate::{
    typing_burst, unlock, DocKind, EditReport, OpenError, Precondition, Session, SessionError,
    Target, Version, WriteMeta, WriteOutcome,
};

/// The extensions of the documents a session writes, in lower case and without the dot.
pub const DOCUMENT_EXTENSIONS: [&str; 4] = ["docx", "docm", "dotx", "doc"];

/// How a document is written.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct DocumentOptions<'a> {
    /// The burst of typing the write belongs to: its writes are one step to undo. See
    /// [`typing_burst`].
    pub burst: Option<&'a str>,
    /// Where the change will land, for [`SessionEvent::Intent`](crate::SessionEvent::Intent), as
    /// [`amba_office::activity::intent_docx`] tells it from operations. The session looks up
    /// headings and the like in the document as it is before the change.
    pub places: TargetSet,
}

impl<'a> DocumentOptions<'a> {
    /// As a write of the burst of typing `id` ([`typing_burst::valid_id`]).
    pub fn with_burst(mut self, id: &'a str) -> Self {
        self.burst = Some(id);
        self
    }

    /// With the places the change will land at.
    pub fn with_places(mut self, places: TargetSet) -> Self {
        self.places = places;
        self
    }

    fn check(&self) -> Result<(), SessionError> {
        if self.burst.is_none_or(typing_burst::valid_id) {
            return Ok(());
        }
        Err(SessionError::invalid("bad_burst", "bad burst id"))
    }
}

/// What an edit of a document did.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct DocumentReport {
    /// One line per applied step, in order.
    pub applied: Vec<String>,
    /// Paragraphs and tables of the body before the edit.
    pub blocks_before: usize,
    /// Paragraphs and tables of the body after it.
    pub blocks_after: usize,
    /// What the edit declared to change.
    pub scope: DocScope,
    /// The check of the new document against the old one. For a `.doc` this is the check of the
    /// `.docx` the edit ran on; the saved `.doc` was checked too.
    pub gate: GateReport,
}

/// A document, saved.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct DocumentOutcome {
    /// The write.
    pub write: WriteOutcome,
    /// What changed.
    pub report: DocumentReport,
}

/// Refuses a file that is not a document the session writes.
fn check_type(path: &Path) -> Result<(), SessionError> {
    if DOCUMENT_EXTENSIONS.contains(&ext(path).as_str()) {
        return Ok(());
    }
    Err(SessionError::invalid(
        "unsupported_type",
        format!(
            "{} is not a .docx/.docm/.dotx/.doc document",
            path.display()
        ),
    ))
}

/// Whether `bytes` are in the older binary format, by their first bytes.
fn is_binary(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0])
}

/// The `.docx` form of the `.doc` file `bytes`; a protected one needs its key ([`unlock`]).
pub(crate) fn twin(bytes: &[u8]) -> Result<Vec<u8>, SessionError> {
    let plain = unlock::plain(bytes)?;
    let converted = doc::convert(&plain);
    Ok(converted
        .map_err(|e| OpenError::refused(e.code(), &e))?
        .docx)
}

/// The `.docx` form of the document `bytes` at `path`: a `.doc` converted, an encrypted package
/// decrypted, any other as it is.
pub(crate) fn package_of(path: &Path, bytes: Vec<u8>) -> Result<Vec<u8>, SessionError> {
    if is_doc(path) {
        twin(&bytes)
    } else {
        Ok(unlock::package(bytes)?)
    }
}

fn unverified(why: impl std::fmt::Display) -> SessionError {
    SessionError::invalid(
        "verification",
        format!("verification failed, nothing was written: {why}"),
    )
}

/// The `.doc` file that carries an edit of `original`: `edited` is the edited form of its
/// `.docx` form `base`. It keeps the password `original` has.
fn save_doc(original: &[u8], base: &[u8], edited: &[u8]) -> Result<Vec<u8>, SessionError> {
    let key = unlock::key_for(original)?;
    let plain = unlock::plain(original)?;
    let refused = |e: SaveError| {
        if e.code.ends_with("_unsupported") {
            SessionError::invalid(e.code, e.to_string())
        } else {
            unverified(e)
        }
    };
    let saved = doc::save_with_base(&plain, base, edited).map_err(refused)?;
    if saved.report.unchanged {
        return Ok(original.to_vec());
    }
    let gate = verify_doc_save(&plain, edited, &saved.bytes);
    if !gate.ok {
        return Err(unverified(gate.problems.join("; ")));
    }
    let Some(key) = key else {
        return Ok(saved.bytes);
    };
    let locked = offcrypto::relock(&saved.bytes, &key)
        .map_err(|e| SessionError::invalid(e.code(), format!("{}: {e}", e.code())))?;
    let gate = verify_relock(&saved.bytes, &locked, &key);
    if !gate.ok {
        return Err(unverified(gate.problems.join("; ")));
    }
    Ok(locked)
}

/// A document to edit, in the form its edit gets.
struct Source<'a> {
    /// The file.
    bytes: &'a [u8],
    /// Its `.docx` form, for a `.doc`.
    twin: Option<Vec<u8>>,
}

impl<'a> Source<'a> {
    /// The file `bytes`; `binary` when it is a `.doc`.
    fn open(bytes: &'a [u8], binary: bool) -> Result<Source<'a>, SessionError> {
        let twin = binary.then(|| twin(bytes)).transpose()?;
        Ok(Source { bytes, twin })
    }

    /// `bytes` as the start of the file `dst`. A `.doc` can become a `.docx`; nothing becomes a
    /// `.doc`.
    fn for_file(bytes: &'a [u8], dst: &Path) -> Result<Source<'a>, SessionError> {
        if is_doc(dst) && !is_binary(bytes) {
            return Err(SessionError::invalid(
                "unsupported_type",
                format!(
                    "{} is .doc: only a .doc can be saved over it",
                    dst.display()
                ),
            ));
        }
        Source::open(bytes, is_binary(bytes))
    }

    fn package(&self) -> &[u8] {
        self.twin.as_deref().unwrap_or(self.bytes)
    }

    /// The bytes of `edited` as a file of the type of `dst`, once the checks let it through.
    fn finish(
        &self,
        mut edited: DocEdited,
        dst: &Path,
    ) -> Result<(Vec<u8>, DocumentReport), SessionError> {
        let package = self.package();
        let untracked = edited.untracked.as_deref();
        let gate = verify_docx_edit(package, &edited.bytes, &edited.scope, untracked);
        if !gate.ok {
            return Err(unverified(gate.problems.join("; ")));
        }
        if is_doc(dst) {
            if edited.scope.tracked {
                return Err(SessionError::invalid(
                    "doc_revision_unsupported",
                    "doc_revision_unsupported: tracked changes cannot be saved into a .doc yet; \
                     save a .docx copy",
                ));
            }
            edited.bytes = save_doc(self.bytes, package, &edited.bytes)?;
        }
        let report = DocumentReport {
            applied: edited.applied,
            blocks_before: edited.blocks_before,
            blocks_after: edited.blocks_after,
            scope: edited.scope,
            gate,
        };
        Ok((edited.bytes, report))
    }
}

/// Runs `edit` on the document `from` and checks the result as a write to `dst` would, without
/// writing anything: a rehearsal. `dst` only says which type of file it would be.
pub fn check_document_edit(
    dst: &Path,
    from: &[u8],
    edit: impl FnOnce(&[u8]) -> Result<DocEdited, SessionError>,
) -> Result<DocumentReport, SessionError> {
    check_type(dst)?;
    let from = unlock::package_in(from)?;
    let source = Source::for_file(&from, dst)?;
    let edited = edit(source.package())?;
    Ok(source.finish(edited, dst)?.1)
}

/// Edits `source` for `w`, the write of `t`, and checks the result.
fn work_out(
    w: &mut Writing<'_>,
    t: &Target,
    source: Source<'_>,
    mut places: TargetSet,
    edit: impl FnOnce(&[u8]) -> Result<DocEdited, SessionError>,
) -> Result<(Made, DocumentReport), SessionError> {
    for place in &mut places.targets {
        *place = resolve_docx(place, source.package());
    }
    w.intent(places);
    let edited = port(|| edit(source.package()))?;
    let (bytes, report) = source.finish(edited, &t.path)?;
    let made = Made {
        bytes,
        kind: DocKind::Document,
        summary: report.applied.join("; "),
        places: applied_docx(&report.scope, report.blocks_after),
        whole_file: false,
        stamp: !is_doc(&t.path),
        report: EditReport::default(),
        patch: None,
    };
    Ok((made, report))
}

impl Session {
    /// Edits a `.docx`, `.docm`, `.dotx` or `.doc` file and saves it in its own format.
    ///
    /// `edit` gets the document as a `.docx` package, also for a `.doc`, and answers the edited
    /// package, as the functions of [`amba_office::docx`] and [`amba_office::edit_docx`] do. Its
    /// result is checked against what it declares to have changed. An error of `edit` is the
    /// error of the call, and nothing is written; give a refusal a code of your own with
    /// [`SessionError::invalid`]. A change a `.doc` cannot hold is refused with a code that starts
    /// with `doc_` and ends with `_unsupported`.
    ///
    /// `edit` runs with the file's lock held. Keep it short, and do not write through the session
    /// in it: such a write is refused.
    ///
    /// ```no_run
    /// use amba_office::docx::para_edit::{edit_paragraph_text, ParaError};
    /// use amba_office_session::{
    ///     Actor, DocumentOptions, Precondition, Session, SessionError, Target, Version, WriteMeta,
    /// };
    ///
    /// /// Types `new` over the first paragraph, which the person saw as `old` in version `seen`.
    /// /// Answers the version to make the next change on.
    /// fn type_text(
    ///     s: &Session,
    ///     t: &Target,
    ///     seen: &Version,
    ///     (old, new): (&str, &str),
    ///     burst: &str,
    /// ) -> Result<Option<Version>, SessionError> {
    ///     let meta = WriteMeta::new(&Actor::Owner, "page");
    ///     let base = Precondition::Version(seen.clone());
    ///     let options = DocumentOptions::default().with_burst(burst);
    ///     let out = s.edit_document(t, &base, options, &meta, |package| {
    ///         match edit_paragraph_text(package, 0, old, new) {
    ///             Ok(done) => Ok(done.edited),
    ///             Err(ParaError::Refused(r)) => Err(SessionError::invalid(r.code(), r.message())),
    ///             Err(ParaError::Failed(m)) => Err(SessionError::invalid("edit", m)),
    ///         }
    ///     })?;
    ///     Ok(out.write.version)
    /// }
    /// ```
    pub fn edit_document(
        &self,
        t: &Target,
        base: &Precondition,
        o: DocumentOptions<'_>,
        m: &WriteMeta<'_>,
        edit: impl FnOnce(&[u8]) -> Result<DocEdited, SessionError>,
    ) -> Result<DocumentOutcome, SessionError> {
        o.check()?;
        check_type(&t.path)?;
        self.check_document_size(&t.path)?;
        let mut w = self.begin(t, base, m)?;
        w.burst = o.burst;
        let now = w.now.take().ok_or(SessionError::NotFound)?;
        let source = Source::open(&now.0, is_doc(&t.path))?;
        let (made, report) = work_out(&mut w, t, source, o.places, edit)?;
        w.now = Some(now);
        let write = w.finish(made, |_, _, _, _| {})?;
        self.documents().invalidate(&t.path);
        Ok(DocumentOutcome { write, report })
    }

    /// Writes the document `from`, such as a template or another file, with `edit` applied, as
    /// the file `t`. When `t` exists, `base` must allow to write over it; its own content is not
    /// part of the result. A `.doc` may be saved as a `.docx`, not the other way round. This is
    /// never part of a burst of typing, whatever `o` says. An encrypted package as `from` gives the
    /// file its password.
    pub fn write_document_from(
        &self,
        t: &Target,
        from: &[u8],
        base: &Precondition,
        o: DocumentOptions<'_>,
        m: &WriteMeta<'_>,
        edit: impl FnOnce(&[u8]) -> Result<DocEdited, SessionError>,
    ) -> Result<DocumentOutcome, SessionError> {
        check_type(&t.path)?;
        let package = unlock::package_in(from)?;
        let source = Source::for_file(&package, &t.path)?;
        let mut w = self.begin_from(t, base, m, from)?;
        let (made, report) = work_out(&mut w, t, source, o.places, edit)?;
        let write = w.finish(made, |_, _, _, _| {})?;
        self.documents().invalidate(&t.path);
        Ok(DocumentOutcome { write, report })
    }

    /// The file `t` as a `.docx` package, for reading.
    pub(crate) fn document_package(&self, t: &Target) -> Result<Vec<u8>, SessionError> {
        check_type(&t.path)?;
        package_of(
            &t.path,
            there(|| std::fs::read(&t.path)).map_err(read_error)?,
        )
    }

    /// [`document_package`](Session::document_package) of version `base`.
    pub(crate) fn document_package_at(
        &self,
        t: &Target,
        base: &Version,
    ) -> Result<Vec<u8>, SessionError> {
        let package = self.document_package(t)?;
        // After the read: the bytes of a file replaced meanwhile are not those of `base`.
        check_base(&t.path, &version_of(&t.path)?, base)?;
        Ok(package)
    }

    fn check_document_size(&self, path: &Path) -> Result<(), SessionError> {
        let size = there(|| std::fs::metadata(path)).map_err(read_error)?.len();
        let max = self.limits().document_bytes;
        if size <= max {
            return Ok(());
        }
        Err(SessionError::over(
            "too_large",
            format!("{} is larger than {} MB", path.display(), max / 1024 / 1024),
            max,
            Some(size),
        ))
    }
}
