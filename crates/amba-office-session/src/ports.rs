//! What the app implements: who is busy with a file, and where old versions are kept.

use std::fmt;
use std::path::Path;
use std::sync::Arc;

use amba_office::clock::LocalTime;
use amba_office::gate::ChangedCell;
use amba_office::text::FontLibrary;

use crate::{Actor, EventSink, Hash, StoreError, WriteMeta};

/// The fonts that charts are drawn and text documents laid out with. They must not change
/// while a session runs. A [`FontLibrary`] is one; an app that loads its fonts
/// late, or shares them, implements this itself.
pub trait FontSource: Send + Sync {
    /// The fonts. Asked when the first chart is drawn or document laid out, on the thread that
    /// does it, so the answer may take the time to load them.
    fn fonts(&self) -> &FontLibrary;
}

impl FontSource for FontLibrary {
    fn fonts(&self) -> &FontLibrary {
        self
    }
}

/// Tells the time for `TODAY()` and `NOW()`. A closure is one.
pub trait Clock: Send + Sync {
    /// The date and time now, as the clock on the person's wall shows them. `None` when that is not
    /// known: the formulas then keep the values the file has.
    ///
    /// Asked once when a workbook is opened and once for each write, so that what is checked, what
    /// is written and what is shown after it have the same moment.
    fn local_time(&self) -> Option<LocalTime>;
}

impl<F: Fn() -> Option<LocalTime> + Send + Sync> Clock for F {
    fn local_time(&self) -> Option<LocalTime> {
        self()
    }
}

/// What a [`Session`](crate::Session) gets from the app.
#[derive(Clone)]
#[non_exhaustive]
pub struct Ports {
    /// The fonts of charts and text documents.
    pub fonts: Arc<dyn FontSource>,
    /// Hears what happens to files, if anyone does.
    pub events: Option<Arc<dyn EventSink>>,
    /// Keeps the bytes from before each write. Without a store the session refuses to write;
    /// [`NoRevisions`] is the store of an app that wants no history.
    pub revisions: Option<Arc<dyn RevisionStore>>,
    /// Says who else is working on a file. Without a guard nobody ever is.
    pub busy: Option<Arc<dyn BusyGuard>>,
    /// Says what time it is. Without a clock `TODAY()`, `NOW()` and what depends on them keep the
    /// values the file has, in views and in writes.
    pub clock: Option<Arc<dyn Clock>>,
}

impl Ports {
    /// Fonts only: nobody listens to events, and files are not written.
    pub fn new(fonts: impl FontSource + 'static) -> Ports {
        Ports {
            fonts: Arc::new(fonts),
            events: None,
            revisions: None,
            busy: None,
            clock: None,
        }
    }

    /// With a listener.
    pub fn with_events(mut self, events: Arc<dyn EventSink>) -> Ports {
        self.events = Some(events);
        self
    }

    /// With a revision store, so files can be written.
    pub fn with_revisions(mut self, store: Arc<dyn RevisionStore>) -> Ports {
        self.revisions = Some(store);
        self
    }

    /// With a guard.
    pub fn with_busy(mut self, guard: Arc<dyn BusyGuard>) -> Ports {
        self.busy = Some(guard);
        self
    }

    /// With a clock: a workbook shows today's values of formulas that depend on the time, and a
    /// write saves those of its own moment. Opening a file never changes it.
    pub fn with_clock(mut self, clock: impl Clock + 'static) -> Ports {
        self.clock = Some(Arc::new(clock));
        self
    }

    pub(crate) fn now(&self) -> Option<LocalTime> {
        self.clock.as_ref()?.local_time()
    }
}

/// When a [`BusyGuard`] is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum BusyPhase {
    /// Before the session waits for the file's lock.
    BeforeLock,
    /// With the lock held, just before the file is read. Someone may have started to work on
    /// the file since the first question.
    InsideLock,
}

/// Who is working on a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Holder {
    /// A name for people, when there is one.
    pub label: Option<String>,
    another_program: bool,
}

impl Holder {
    /// A holder with a name.
    pub fn named(label: impl Into<String>) -> Holder {
        Holder {
            label: Some(label.into()),
            another_program: false,
        }
    }

    /// A program outside the app that has the file open.
    pub fn another_program() -> Holder {
        Holder {
            label: None,
            another_program: true,
        }
    }

    /// Whether a program outside the app has the file open, and not another write or an agent.
    /// The file is free once it is closed there, so ask the person to do that.
    pub fn is_another_program(&self) -> bool {
        self.another_program
    }
}

/// Says whether someone else is working on a file for longer than one write, such as an agent
/// in the middle of a task.
///
/// The session knows by itself when a write is going on. Do not answer that here: in the
/// [`InsideLock`](BusyPhase::InsideLock) phase the asking write itself holds the lock.
pub trait BusyGuard: Send + Sync {
    /// `Err` refuses the write of `actor` to `file`. Must not lock a file, call the session or
    /// block.
    fn check(&self, file: &Path, actor: &Actor, phase: BusyPhase) -> Result<(), Holder>;
}

/// The name a [`RevisionStore`] gave a revision.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RevisionId(String);

impl RevisionId {
    /// The revision called `id`.
    pub fn new(id: impl Into<String>) -> RevisionId {
        RevisionId(id.into())
    }

    /// The name as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RevisionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The kind of document a revision belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocKind {
    /// A spreadsheet.
    Workbook,
    /// A text document.
    Document,
    /// A presentation.
    Deck,
    /// Any other file.
    Other,
}

impl DocKind {
    /// The kind for the extension of `path`.
    pub fn of_path(path: &Path) -> DocKind {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        match ext.to_ascii_lowercase().as_str() {
            "xlsx" | "xlsm" | "xltx" | "xltm" | "xls" | "xlsb" | "ods" | "csv" | "tsv" => {
                DocKind::Workbook
            }
            "docx" | "docm" | "dotx" | "dotm" | "doc" => DocKind::Document,
            "pptx" | "pptm" | "potx" | "potm" | "ppt" => DocKind::Deck,
            _ => DocKind::Other,
        }
    }
}

/// A change about to be written, for [`RevisionStore::record`].
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct NewRevision<'a> {
    /// The file's [`store_key`](crate::Target::store_key).
    pub key: &'a str,
    /// The file's bytes before the change.
    pub before: &'a [u8],
    /// The hash of `before`.
    pub before_hash: Hash,
    /// The hash of the bytes about to be written.
    pub after_hash: Hash,
    /// Who writes, and why.
    pub meta: &'a WriteMeta<'a>,
    /// The kind of document.
    pub kind: DocKind,
    /// What changed, for the file's history. It can hold text of the file, so that of a
    /// [`protected`](NewRevision::protected) one is a neutral sentence, unless the store
    /// [takes the content](RevisionStore::takes_protected_content).
    pub summary: String,
    /// The cells that changed; empty for documents without cells, and for a
    /// [`protected`](NewRevision::protected) file as the summary is neutral.
    pub cells: &'a [ChangedCell],
    /// The file has a password, before the change or after it. `before` is as it is on the disk:
    /// of an encrypted file it holds the encrypted bytes.
    pub protected: bool,
}

impl<'a> NewRevision<'a> {
    /// A change from `before` to the bytes with `after_hash`; no summary and no cells.
    pub fn new(
        key: &'a str,
        before: &'a [u8],
        after_hash: Hash,
        kind: DocKind,
        meta: &'a WriteMeta<'a>,
    ) -> NewRevision<'a> {
        NewRevision {
            key,
            before,
            before_hash: Hash::of(before),
            after_hash,
            meta,
            kind,
            summary: String::new(),
            cells: &[],
            protected: false,
        }
    }

    /// With a description of the change.
    pub fn with_summary(mut self, summary: impl Into<String>) -> Self {
        self.summary = summary.into();
        self
    }

    /// With the cells that changed.
    pub fn with_cells(mut self, cells: &'a [ChangedCell]) -> Self {
        self.cells = cells;
        self
    }

    /// Of a file with a password, or not.
    pub fn with_protected(mut self, protected: bool) -> Self {
        self.protected = protected;
        self
    }
}

/// A later write of the same burst of typing, for [`RevisionStore::amend`].
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Amendment<'a> {
    /// The file's [`store_key`](crate::Target::store_key).
    pub key: &'a str,
    /// The revision of the burst.
    pub id: &'a RevisionId,
    /// The hash the revision ended at until now.
    pub from: Hash,
    /// The bytes just written, where it ends from now on.
    pub after: &'a [u8],
    /// The hash of `after`.
    pub after_hash: Hash,
}

impl<'a> Amendment<'a> {
    /// Revision `id` of the file `key` goes on from the content `from` to `after`.
    pub fn new(key: &'a str, id: &'a RevisionId, from: Hash, after: &'a [u8]) -> Amendment<'a> {
        Amendment {
            key,
            id,
            from,
            after,
            after_hash: Hash::of(after),
        }
    }
}

/// What a store knows about a revision.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RevisionInfo {
    /// Who made the change.
    pub actor: Actor,
    /// The hash of the file before it.
    pub before_hash: Hash,
    /// The hash of the file after it; `None` when the store was never told. Such a revision
    /// cannot be undone through the session.
    pub after_hash: Option<Hash>,
    /// The kind of document.
    pub kind: DocKind,
}

impl RevisionInfo {
    /// What is known about a change by `actor`.
    pub fn new(
        actor: Actor,
        before_hash: Hash,
        after_hash: Option<Hash>,
        kind: DocKind,
    ) -> RevisionInfo {
        RevisionInfo {
            actor,
            before_hash,
            after_hash,
            kind,
        }
    }
}

/// Keeps the old versions of files, so a change can be undone.
///
/// `key` is the file's [`store_key`](crate::Target::store_key). The session calls a store while
/// it holds the file's lock, so a store must not call the session or lock a file.
pub trait RevisionStore: Send + Sync {
    /// Keeps the bytes from before a change. Called before the file is written, and the write
    /// happens only when this succeeds, so the revision must be readable when it returns. A store
    /// that keeps files calls [`sync_folder`](crate::sync_folder), so that a power loss does not
    /// take the revision and leave the change.
    ///
    /// `None` says that the store keeps no history of this file. The write then goes ahead and
    /// its outcome is [`Recorded::No`](crate::Recorded::No).
    fn record(&self, revision: NewRevision<'_>) -> Result<Option<RevisionId>, StoreError>;

    /// The write that revision `id` was recorded for failed, so the file never changed. The
    /// store may drop the revision. A failure here is not reported to the person.
    fn abandon(&self, key: &str, id: &RevisionId) -> Result<(), StoreError>;

    /// What is known about revision `id`.
    fn info(&self, key: &str, id: &RevisionId) -> Result<RevisionInfo, StoreError>;

    /// The file's bytes from before revision `id`. The store checks them against the hash it
    /// recorded and answers [`StoreError::Damaged`] when they differ.
    fn snapshot(&self, key: &str, id: &RevisionId) -> Result<Vec<u8>, StoreError>;

    /// The bytes with this hash, if a revision of the file still holds them.
    fn bytes_with_hash(&self, key: &str, hash: &Hash) -> Result<Option<Vec<u8>>, StoreError>;

    /// Whether [`record`](RevisionStore::record) gets the summary and the cells of a change to a
    /// file with a password. They are text of the file, decrypted: say yes only when the store keeps
    /// its records in memory or encrypts them.
    fn takes_protected_content(&self) -> bool {
        false
    }

    /// Whether the store implements [`amend`](RevisionStore::amend). When it does not, each write
    /// of a burst of typing gets a revision of its own, recorded before the write as always.
    fn can_amend(&self) -> bool {
        false
    }

    /// Moves the end of a revision: a burst of typing went on, and the revision now ends at the
    /// bytes just written. What it keeps from before the burst stays as it is, so undoing it
    /// takes the whole burst back.
    ///
    /// Called after the file was written. The store refuses when the revision does not end at
    /// [`from`](Amendment::from), and changes it in one step: a revision that still ends at
    /// `from` is harmless, because undo refuses it, but one that is half written is lost. After
    /// an error the session records a revision of the last write alone.
    fn amend(&self, amendment: Amendment<'_>) -> Result<(), StoreError> {
        let _ = amendment;
        Err(StoreError::Failed(
            "the store does not amend revisions".into(),
        ))
    }
}

/// The store of an app that wants no history: nothing is kept and nothing can be undone.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoRevisions;

impl RevisionStore for NoRevisions {
    fn record(&self, _: NewRevision<'_>) -> Result<Option<RevisionId>, StoreError> {
        Ok(None)
    }

    fn abandon(&self, _: &str, _: &RevisionId) -> Result<(), StoreError> {
        Ok(())
    }

    fn info(&self, _: &str, _: &RevisionId) -> Result<RevisionInfo, StoreError> {
        Err(StoreError::NotFound)
    }

    fn snapshot(&self, _: &str, _: &RevisionId) -> Result<Vec<u8>, StoreError> {
        Err(StoreError::NotFound)
    }

    fn bytes_with_hash(&self, _: &str, _: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(None)
    }
}
