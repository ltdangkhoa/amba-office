//! The one way a file is written: checks and lock ([`Session::begin`]), then the change, then
//! revision, rename and events ([`Writing::finish`]).
//!
//! The order matters. Everything that can refuse a write runs before the file is touched. The
//! revision is recorded before the rename, so there is no moment when the file has changed and
//! the old bytes are nowhere. Everything after the rename may only add to the answer: a write
//! that happened is never reported as an error.
//!
//! A write that joins a burst of typing ([`crate::typing_burst`]) has its revision already: the
//! one of the burst, which keeps the bytes from before the first key. The file is written first
//! and the revision's end moved after it. A crash in between leaves a revision that ends at an
//! older content than the file has, and undo refuses that.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use amba_office::activity::TargetSet;
use amba_office::clock::LocalTime;
use amba_office::edit::Edited;
use amba_office::gate::{ChangedCell, GateReport};
use amba_office::xlsx::cell_patch::CellPatch;
use amba_office::xlsx::recalc::RecalcStats;
use amba_office::xlsx::scope::EditScope;

use crate::document_links::{is_current, other_layout};
use crate::error::read_error;
use crate::held;
use crate::held::there;
use crate::lock::{lock, lock_within, FileLock};
use crate::older;
use crate::seen;
use crate::view_cache::ViewCache;
use crate::{
    atomic, typing_burst, unlock, Actor, Amendment, BusyPhase, DocKind, Hash, NewRevision,
    RevisionId, RevisionStore, Session, SessionError, SessionEvent, Stage, Target, Version,
    WriteMeta,
};

/// The state a file must be in for a write to happen, checked with the file's lock held on the
/// bytes the write replaces. Anything else is a [`Conflict`](SessionError::Conflict).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Precondition {
    /// This version, for a change made on a view of the file. One that names the layout of the view
    /// ([`PageLayout::seen`](crate::page_layout::PageLayout::seen)) asks for that one too.
    Version(Version),
    /// This content, for a file replaced as a whole.
    Hash(Hash),
    /// No file at all.
    MustNotExist,
    /// Whatever is there now, for a change that is worked out from the bytes just read.
    Any,
}

/// What happened to the bytes from before a write.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Recorded {
    /// The store keeps them under this revision.
    Revision(RevisionId),
    /// The write went on with a burst of typing. This is the revision of the burst: it keeps the
    /// bytes from before the first write, and ends at this one now.
    Amended(RevisionId),
    /// There were none: the write created the file.
    NewFile,
    /// They are gone: the target has no store key, or the store keeps no history.
    No,
    /// They are still the file: the change left the content as it was, and nothing was written.
    Unchanged,
}

impl Recorded {
    /// The revision whose undo takes the write back, if there is one.
    pub fn revision(&self) -> Option<&RevisionId> {
        match self {
            Recorded::Revision(id) | Recorded::Amended(id) => Some(id),
            _ => None,
        }
    }
}

/// What a spreadsheet edit did.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct EditReport {
    /// One line per applied operation, in order.
    pub applied: Vec<String>,
    /// What the recalculation of cached values did.
    pub recalc: RecalcStats,
    /// What the edit declared to change.
    pub scope: EditScope,
    /// The check of the new file against the old one.
    pub gate: GateReport,
    /// The edit replaced only the text of its cells, their formats or the sizes it set, without
    /// saving the sheet anew.
    pub fast: bool,
}

/// A finished write.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct WriteOutcome {
    /// The version of the written file, for the next change. `None`: the file was written but
    /// its version is not known, or another program has already replaced it. Read it again.
    pub version: Option<Version>,
    /// The hash of the bytes written.
    pub after_hash: Hash,
    /// Where the old bytes are.
    pub recorded: Recorded,
    /// The size of the written file; 0 when nothing was written.
    pub bytes_written: usize,
    /// What changed, for spreadsheet edits. Empty for a file written as a whole.
    pub report: EditReport,
}

thread_local! {
    /// Set while this thread is inside a guard, store, sink or planner.
    static IN_PORT: Cell<bool> = const { Cell::new(false) };
}

/// Runs a call into the app: its guard, store, sink or planner.
pub(crate) fn port<T>(f: impl FnOnce() -> T) -> T {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            IN_PORT.set(self.0);
        }
    }
    let _reset = Reset(IN_PORT.replace(true));
    f()
}

/// A port that writes would wait for a lock while one is held, in an order nobody chose.
fn not_in_a_port() -> Result<(), SessionError> {
    if IN_PORT.get() {
        return Err(SessionError::failed(
            Stage::Lock,
            "the session was called from inside its own guard, store, event sink or planner",
        ));
    }
    Ok(())
}

/// The next number of the file `path` (canonical). One table for the process, like the locks:
/// two sessions number the writes of a file together.
fn next_seq(path: &Path) -> u64 {
    static SEQ: LazyLock<Mutex<HashMap<PathBuf, u64>>> = LazyLock::new(Default::default);
    let mut seq = SEQ.lock().unwrap_or_else(|e| e.into_inner());
    let n = seq.entry(path.to_path_buf()).or_default();
    *n += 1;
    *n
}

/// The file at `path` with the version its bytes belong to; `None` when there is no file.
///
/// On Windows this waits up to `wait` for another program that does not let others read the file.
pub(crate) fn read_stable(
    path: &Path,
    wait: Duration,
) -> Result<Option<(Vec<u8>, Version)>, SessionError> {
    // A dangling link is there, and not readable.
    if there(|| path.symlink_metadata()).is_err() {
        return Ok(None);
    }
    let mut version = Version::of_file(path).map_err(read_error)?;
    for _ in 0..3 {
        let bytes = read_when_free(path, wait)?;
        let after = Version::of_file(path).map_err(read_error)?;
        if after == version {
            return Ok(Some((bytes, version)));
        }
        version = after;
    }
    Err(SessionError::conflict(
        Some(version),
        "another program keeps writing the file",
    ))
}

fn read_when_free(path: &Path, wait: Duration) -> Result<Vec<u8>, SessionError> {
    let start = Instant::now();
    loop {
        match there(|| std::fs::read(path)) {
            Err(e) if !held::in_use(&e, path) => return Err(read_error(e)),
            Err(_) if !held::freed(path, start, wait) => return Err(held::busy()),
            Err(_) => {}
            Ok(bytes) => return Ok(bytes),
        }
    }
}

/// A change worked out, not written yet.
pub(crate) struct Made {
    pub bytes: Vec<u8>,
    pub kind: DocKind,
    /// The text of the revision.
    pub summary: String,
    pub places: TargetSet,
    pub whole_file: bool,
    /// Write [`WriteMeta::stamp`] into the document.
    pub stamp: bool,
    pub report: EditReport,
    pub patch: Option<CellPatch>,
}

impl Made {
    /// The file replaced as a whole by `bytes`.
    pub fn whole(path: &Path, bytes: Vec<u8>, summary: impl Into<String>) -> Made {
        Made {
            bytes,
            kind: DocKind::of_path(path),
            summary: summary.into(),
            places: whole_file(path),
            whole_file: true,
            stamp: false,
            report: EditReport::default(),
            patch: None,
        }
    }

    /// An edit of a workbook that its check has passed.
    pub fn edited(e: Edited, gate: GateReport) -> Made {
        Made {
            bytes: e.bytes,
            kind: DocKind::Workbook,
            summary: e.applied.join("; "),
            places: amba_office::activity::applied_xlsx(&e.scope),
            whole_file: false,
            stamp: true,
            report: EditReport {
                applied: e.applied,
                recalc: e.recalc,
                scope: e.scope,
                gate,
                fast: false,
            },
            patch: None,
        }
    }
}

/// The places of a change to the whole file.
fn whole_file(path: &Path) -> TargetSet {
    use amba_office::activity::{whole_file, FileKind};
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    whole_file(FileKind::from_extension(ext))
}

/// A file about to be written: its lock is held and its state was the expected one.
pub(crate) struct Writing<'a> {
    session: &'a Session,
    store: Arc<dyn RevisionStore>,
    target: &'a Target,
    meta: &'a WriteMeta<'a>,
    /// The file itself, when `target` names a link to it.
    pub file: PathBuf,
    /// The content now and its version; `None` when the file does not exist. Of an encrypted
    /// package it is the decrypted one, unless the write replaces the file.
    pub now: Option<(Vec<u8>, Version)>,
    /// The bytes of the file, when `now` is not them.
    encrypted: Option<Vec<u8>>,
    /// The encrypted file whose password a written package gets.
    password_of: PasswordOf,
    /// What the write is made from has a password, and may not get out without one.
    source_protected: bool,
    /// The person agreed to that, or an undo puts back what was there.
    unprotected: bool,
    /// The file has a password before or after the write.
    private: bool,
    now_hash: Option<Hash>,
    seq: u64,
    /// The burst of typing this write is part of.
    pub burst: Option<&'a str>,
    /// An `Intent` was sent and nothing after it.
    announced: bool,
    /// Dropped last, after the final event.
    _lock: FileLock,
}

/// Which password a written package gets. A decrypted package is written nowhere else than into
/// a file the caller asked to replace.
enum PasswordOf {
    /// None: the bytes are written as they are.
    Nothing,
    /// That of the file that is written.
    ThisFile,
    /// That of this file.
    Other(Vec<u8>),
}

impl Session {
    /// Steps 1 to 4 of a write that changes the file: who may, the lock, the bytes, the
    /// precondition. An encrypted package is decrypted, and gets its password again.
    pub(crate) fn begin<'a>(
        &'a self,
        target: &'a Target,
        base: &Precondition,
        meta: &'a WriteMeta<'a>,
    ) -> Result<Writing<'a>, SessionError> {
        let mut w = self.begin_over(target, base, meta)?;
        w.decrypt()?;
        Ok(w)
    }

    /// [`begin`](Session::begin) of a write that makes the file from the content of another,
    /// `from`, and with the password that one has, if it is an encrypted package.
    pub(crate) fn begin_from<'a>(
        &'a self,
        target: &'a Target,
        base: &Precondition,
        meta: &'a WriteMeta<'a>,
        from: &[u8],
    ) -> Result<Writing<'a>, SessionError> {
        let mut w = self.begin_over(target, base, meta)?;
        w.source_protected = unlock::has_chosen_password(from);
        if unlock::is_package(from) {
            w.password_of = PasswordOf::Other(from.to_vec());
        }
        Ok(w)
    }

    /// [`begin`](Session::begin) of a write that replaces the file, whatever is in it. The bytes
    /// are written as they are.
    pub(crate) fn begin_over<'a>(
        &'a self,
        target: &'a Target,
        base: &Precondition,
        meta: &'a WriteMeta<'a>,
    ) -> Result<Writing<'a>, SessionError> {
        not_in_a_port()?;
        let ports = self.ports();
        let store = ports.revisions.clone().ok_or_else(|| {
            SessionError::invalid(
                "no_revision_store",
                "the session has no revision store, so it does not write files",
            )
        })?;
        let path = target.path.as_path();
        let free = |phase| match &ports.busy {
            Some(guard) => {
                port(|| guard.check(path, meta.actor, phase)).map_err(SessionError::busy)
            }
            None => Ok(()),
        };
        free(BusyPhase::BeforeLock)?;
        let held = match meta.actor {
            Actor::Owner => lock_within(path, self.limits().owner_wait)?,
            Actor::Agent { .. } => lock(path)?,
        };
        free(BusyPhase::InsideLock)?;
        let file = held.path().to_path_buf();
        if let Precondition::Version(want) = base {
            // Before the whole file is read for nothing.
            check_base(&file, &Version::of_file(&file).map_err(read_error)?, want)?;
        }
        let now = read_stable(&file, self.limits().owner_wait)?;
        let mut now_hash = None;
        match (base, &now) {
            (Precondition::Any, _) | (Precondition::MustNotExist, None) => {}
            (Precondition::MustNotExist, Some((_, v))) => return Err(exists(Some(v.clone()))),
            (_, None) => return Err(SessionError::NotFound),
            (Precondition::Version(want), Some((bytes, v))) => {
                check_base(&file, v, want)?;
                if seen::differs(&file, v, bytes) {
                    // The views of this version show the content from before, so the next
                    // question reads the file again. That content is then the one of the version.
                    seen::forget(&file);
                    self.drop_views(path);
                    self.drop_views(&file);
                    return Err(SessionError::conflict(
                        Some(v.clone()),
                        "another program changed its content and left its time and size",
                    ));
                }
            }
            (Precondition::Hash(want), Some((bytes, v))) => {
                let hash = Hash::of(bytes);
                if hash != *want {
                    return Err(SessionError::conflict(
                        Some(v.clone()),
                        "its content is not what the change was made for",
                    ));
                }
                now_hash = Some(hash);
            }
        }
        if let Some((bytes, _)) = &now {
            // Only a build that reads the file knows whether it has a password to keep.
            older::readable(bytes)?;
        }
        Ok(Writing {
            session: self,
            store,
            target,
            meta,
            seq: next_seq(&file),
            file,
            now,
            encrypted: None,
            password_of: PasswordOf::Nothing,
            source_protected: false,
            unprotected: meta.unprotected,
            private: false,
            now_hash,
            burst: None,
            announced: false,
            _lock: held,
        })
    }

    /// Runs `f` with the lock the session's writes take, for app writers that do not go through
    /// a session yet. Waits for as long as the file is locked.
    #[doc(hidden)]
    pub fn with_lock<T>(&self, path: &Path, f: impl FnOnce() -> T) -> Result<T, SessionError> {
        not_in_a_port()?;
        let _held = lock(path)?;
        Ok(f())
    }
}

pub(crate) fn same_version(now: &Version, want: &Version) -> Result<(), SessionError> {
    if now == want {
        return Ok(());
    }
    Err(SessionError::conflict(
        Some(now.clone()),
        format!("the change was made on version {want}"),
    ))
}

/// Whether a change on `base` can be made on the file at `now`: it is the same version, and the
/// layout `base` names, if any, is the last one a viewer of the file was answered with.
pub(crate) fn check_base(file: &Path, now: &Version, base: &Version) -> Result<(), SessionError> {
    same_version(now, &base.file())?;
    match base.split().1 {
        Some(layout) if !is_current(file, layout) => Err(other_layout(now.clone())),
        _ => Ok(()),
    }
}

pub(crate) fn exists(current: Option<Version>) -> SessionError {
    SessionError::conflict(current, "a file with this name exists")
}

impl Writing<'_> {
    /// The open files of the session that writes.
    pub fn views(&self) -> &ViewCache {
        self.session.views()
    }

    /// The time now, for the formulas that ask for it. Ask once per write.
    pub fn clock(&self) -> Option<LocalTime> {
        self.session.ports().now()
    }

    /// Decrypts the file when it is an encrypted package. What is written gets its password.
    pub fn decrypt(&mut self) -> Result<(), SessionError> {
        let Some((now, _)) = &mut self.now else {
            return Ok(());
        };
        if self.encrypted.is_none() && unlock::is_package(now) {
            let package = unlock::plain(now)?.into_owned();
            self.encrypted = Some(std::mem::replace(now, package));
            self.password_of = PasswordOf::ThisFile;
        }
        Ok(())
    }

    fn has_chosen_password(&self) -> bool {
        self.on_disk().is_some_and(unlock::has_chosen_password)
    }

    /// Writes the bytes as they are, with the password they have or none.
    pub fn as_they_are(&mut self) {
        self.password_of = PasswordOf::Nothing;
    }

    /// Lets the write take the password off.
    pub fn may_unprotect(&mut self) {
        self.unprotected = true;
    }

    /// Refuses a write that takes a password off unasked, whatever the way it came.
    fn check_password(&mut self, written: &[u8]) -> Result<(), SessionError> {
        let was = self.on_disk().is_some_and(unlock::is_protected);
        let is = unlock::is_protected(written);
        if !self.unprotected {
            let had = self.source_protected || (was && self.has_chosen_password());
            if had && !unlock::has_chosen_password(written) {
                return Err(unprotected("what is written will have no password"));
            }
        }
        self.private = was || is;
        Ok(())
    }

    /// The bytes of the file; `None` when it does not exist.
    pub fn on_disk(&self) -> Option<&[u8]> {
        let now = || self.now.as_ref().map(|(bytes, _)| bytes.as_slice());
        self.encrypted.as_deref().or_else(now)
    }

    /// The size of the file.
    pub fn size(&self) -> u64 {
        self.on_disk().map_or(0, |b| b.len() as u64)
    }

    /// The hash of the bytes of the file, worked out once.
    pub fn hash_now(&mut self) -> Option<Hash> {
        if self.now_hash.is_none() {
            self.now_hash = self.on_disk().map(Hash::of);
        }
        self.now_hash
    }

    /// `bytes` as they go to the disk: a package under the password of the file it belongs to.
    /// The bytes an undo puts back have their password already.
    fn protected(&self, bytes: Vec<u8>) -> Result<Vec<u8>, SessionError> {
        let original = match &self.password_of {
            PasswordOf::Nothing => None,
            PasswordOf::ThisFile => self.encrypted.as_deref(),
            PasswordOf::Other(file) => Some(file.as_slice()),
        };
        match original {
            Some(original) if !unlock::is_package(&bytes) => unlock::relock(&bytes, original),
            _ => Ok(bytes),
        }
    }

    /// Tells the sink where the change will land.
    pub fn intent(&mut self, places: TargetSet) {
        self.announce(places, false);
    }

    /// Tells the sink that the file will be replaced as a whole.
    pub fn intent_whole(&mut self) {
        self.announce(whole_file(&self.target.path), true);
    }

    fn announce(&mut self, places: TargetSet, whole_file: bool) {
        self.announced = true;
        self.tell(SessionEvent::Intent {
            path: self.target.path.clone(),
            seq: self.seq,
            actor: self.meta.actor.clone(),
            places,
            whole_file,
        });
    }

    fn tell(&self, event: SessionEvent) {
        port(|| self.session.emit(event));
    }

    /// The store, for reading revisions.
    pub fn store<T>(&self, f: impl FnOnce(&dyn RevisionStore) -> T) -> T {
        port(|| f(&*self.store))
    }

    /// The revision of the open burst, when this write goes on with it: the same burst, by the
    /// same actor, on exactly the bytes the burst wrote last, and the store can move the end of
    /// that revision.
    fn joined(&mut self) -> Option<RevisionId> {
        let burst = self.burst?;
        let key = self.target.store_key.as_deref()?;
        let before = self.hash_now()?;
        let id = typing_burst::revision_of(&self.file, key, burst, before)?;
        let ends_here = |s: &dyn RevisionStore| {
            s.can_amend()
                && s.info(key, &id)
                    .is_ok_and(|i| i.after_hash == Some(before) && i.actor == *self.meta.actor)
        };
        self.store(ends_here).then_some(id)
    }

    /// Moves the end of the burst's revision `id` to the bytes just written. When the store
    /// fails, the write gets a revision of its own: the bytes from before it are still here.
    fn amend(&self, made: &Made, after_hash: Hash, id: RevisionId) -> Recorded {
        let (Some(key), Some(from)) = (&self.target.store_key, self.now_hash) else {
            return Recorded::No;
        };
        let amendment = Amendment {
            key,
            id: &id,
            from,
            after: &made.bytes,
            after_hash,
        };
        if self.store(|s| s.amend(amendment)).is_ok() {
            return Recorded::Amended(id);
        }
        self.record(made, after_hash).unwrap_or(Recorded::No)
    }

    /// Records the revision, writes the file and tells the sink. `keep` may put a new view of
    /// the written version in the cache.
    pub fn finish(
        mut self,
        mut made: Made,
        keep: impl FnOnce(&ViewCache, &Path, &Version, Option<CellPatch>),
    ) -> Result<WriteOutcome, SessionError> {
        if let Some(name) = self.meta.stamp.filter(|_| made.stamp) {
            // A document that cannot be stamped is still the right document.
            if let Ok(Some(stamped)) = amba_office::core_props::stamp_author(&made.bytes, name) {
                made.bytes = stamped;
            }
        }
        made.bytes = self.protected(made.bytes)?;
        self.check_password(&made.bytes)?;
        let after_hash = Hash::of(&made.bytes);
        let joined = self.joined();
        let mut recorded = match &joined {
            Some(id) => Recorded::Amended(id.clone()),
            None => self.record(&made, after_hash)?,
        };
        let version = match self.put(&made.bytes) {
            Ok(v) => v,
            Err(_) if self.holds(after_hash) => {
                // The rename happened although the disk reported a failure. No version: whoever
                // edits next reads the file first.
                None
            }
            Err(e) => {
                typing_burst::end(&self.file);
                if let (Recorded::Revision(id), Some(key)) = (&recorded, &self.target.store_key) {
                    // Best effort: the revision is of no use, and does no harm.
                    let _ = self.store(|s| s.abandon(key, id));
                }
                return Err(e);
            }
        };
        if let Some(id) = joined {
            recorded = self.amend(&made, after_hash, id);
        }
        match (self.burst, recorded.revision(), &self.target.store_key) {
            (Some(burst), Some(id), Some(key)) => {
                typing_burst::wrote(&self.file, key, burst, id, after_hash)
            }
            _ => typing_burst::end(&self.file),
        }
        self.announced = false;
        let views = self.session.views();
        views.invalidate(&self.target.path);
        views.invalidate(&self.file);
        if let Some(v) = &version {
            seen::wrote(&self.file, v, &made.bytes);
            keep(views, &self.file, v, made.patch);
        }
        self.tell(SessionEvent::Written {
            path: self.target.path.clone(),
            seq: self.seq,
            actor: self.meta.actor.clone(),
            version: version.clone(),
            after_hash,
            revision: recorded.revision().cloned(),
            places: made.places,
            whole_file: made.whole_file,
        });
        Ok(WriteOutcome {
            version,
            after_hash,
            recorded,
            bytes_written: made.bytes.len(),
            report: made.report,
        })
    }

    pub(crate) fn by_owner(&self) -> bool {
        *self.meta.actor == Actor::Owner
    }

    /// Ends without a write, because the change left the content as it was. No revision is kept,
    /// and the sink hears that the announced write did not happen.
    pub fn finish_unchanged(mut self, report: EditReport) -> Result<WriteOutcome, SessionError> {
        let after_hash = self.hash_now().ok_or(SessionError::NotFound)?;
        let (_, version) = self.now.take().ok_or(SessionError::NotFound)?;
        Ok(WriteOutcome {
            version: Some(version),
            after_hash,
            recorded: Recorded::Unchanged,
            bytes_written: 0,
            report,
        })
    }

    fn record(&self, made: &Made, after_hash: Hash) -> Result<Recorded, SessionError> {
        let Some(before) = self.on_disk() else {
            return Ok(Recorded::NewFile);
        };
        let Some(key) = &self.target.store_key else {
            return Ok(Recorded::No);
        };
        let full = !self.private || self.store(|s| s.takes_protected_content());
        let revision = NewRevision {
            key,
            before,
            before_hash: self.now_hash.unwrap_or_else(|| Hash::of(before)),
            after_hash,
            meta: self.meta,
            kind: made.kind,
            summary: match full {
                true => made.summary.clone(),
                false => "changed a file with a password".into(),
            },
            cells: if full { changed_cells(made) } else { &[] },
            protected: self.private,
        };
        match self.store(|s| s.record(revision)) {
            Ok(Some(id)) => Ok(Recorded::Revision(id)),
            Ok(None) => Ok(Recorded::No),
            Err(e) => Err(SessionError::failed(Stage::Record, e.to_string())),
        }
    }

    /// Writes the bytes when the file is still the one that was read.
    fn put(&self, bytes: &[u8]) -> Result<Option<Version>, SessionError> {
        let Some((_, read)) = &self.now else {
            return atomic::create(&self.file, bytes);
        };
        let wait = self.session.limits().owner_wait;
        atomic::replace(&self.file, bytes, wait, || {
            // Programs outside this process take no lock. This leaves them the time of a rename.
            same_version(&Version::of_file(&self.file).map_err(read_error)?, read)
        })
    }

    /// Whether the file has the content that was to be written, and is not simply unchanged.
    fn holds(&self, after: Hash) -> bool {
        self.on_disk().is_none_or(|b| Hash::of(b) != after)
            && std::fs::read(&self.file).is_ok_and(|b| Hash::of(&b) == after)
    }
}

/// The refusal of a write that would take a password off.
pub(crate) fn unprotected(why: &str) -> SessionError {
    SessionError::invalid("crypto_copy_unprotected", why)
}

fn changed_cells(made: &Made) -> &[ChangedCell] {
    &made.report.gate.changed_cells
}

/// A write that was announced and did not happen, whatever the reason, is taken back. This runs
/// before the lock is released.
impl Drop for Writing<'_> {
    fn drop(&mut self) {
        if self.announced {
            self.tell(SessionEvent::Dropped {
                path: self.target.path.clone(),
                seq: self.seq,
                actor: self.meta.actor.clone(),
            });
        }
    }
}
