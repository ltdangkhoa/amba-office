//! The revision store: a full copy of a file from before each change, so the change can be
//! undone.
//!
//! `<root>/<store key>/<id>.bak` holds the bytes and `<id>.json` who changed them, when, and
//! both hashes. The number an id starts with counts the changes of the file. The JSON is
//! written last: a copy without one belongs to a change that never happened.
//!
//! Copies are dropped once a change is on the disk ([`Store::tidy`]), not when it is recorded: a
//! write that fails gives its own copy back, and the one before must still be there. First go
//! those past the limits of the file, then those past the limit of the whole store. The newest
//! copy of an open file always stays.
//!
//! A burst of typing is one change with one copy. Each later write of the burst only moves the
//! hash the change ends at ([`amend`](RevisionStore::amend)).

use std::fs::{File, TryLockError};
use std::io::ErrorKind::NotFound;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use amba_office_session::{
    atomic_write, sync_folder, Actor, Amendment, DocKind, Hash, NewRevision, RevisionId,
    RevisionInfo, RevisionStore, StoreError,
};
use serde::{Deserialize, Serialize};

const MB: u64 = 1024 * 1024;

/// How many undo copies are kept: 200 and 500 MB of a file, 2 GB in all, unless the app says otherwise.
///
/// ```
/// use tauri_plugin_amba_office::Limits;
///
/// let few = Limits::default().with_copies(20).with_total_bytes(100 << 20);
/// assert_eq!(few.file_bytes, Limits::default().file_bytes);
/// ```
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Limits {
    /// Copies of one file.
    pub copies: usize,
    /// Bytes of one file's copies.
    pub file_bytes: u64,
    /// Bytes of all copies.
    pub total_bytes: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            copies: 200,
            file_bytes: 500 * MB,
            total_bytes: 2048 * MB,
        }
    }
}

impl Limits {
    /// These limits with [`copies`](Limits::copies).
    pub fn with_copies(mut self, copies: usize) -> Limits {
        self.copies = copies;
        self
    }

    /// These limits with [`file_bytes`](Limits::file_bytes).
    pub fn with_file_bytes(mut self, bytes: u64) -> Limits {
        self.file_bytes = bytes;
        self
    }

    /// These limits with [`total_bytes`](Limits::total_bytes).
    pub fn with_total_bytes(mut self, bytes: u64) -> Limits {
        self.total_bytes = bytes;
        self
    }
}

type IsOpen = Box<dyn Fn(&str) -> bool + Send + Sync>;

pub struct Store {
    root: PathBuf,
    limits: Limits,
    /// Whether the file with a store key is open.
    is_open: IsOpen,
    /// The bytes of all copies, once counted. Held during every call: one copy is not read
    /// while another call drops it.
    total: Mutex<Option<u64>>,
    /// Held by the first app that runs. Only that one cleans up at start.
    _first: Option<File>,
}

/// What `<id>.json` holds.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Note {
    actor: Who,
    before_hash: String,
    after_hash: String,
    kind: String,
    summary: String,
    tool: String,
    reason: Option<String>,
    /// Milliseconds since 1970.
    time: u64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Who {
    Owner,
    #[serde(rename_all = "camelCase")]
    Agent {
        label: String,
        run_id: Option<String>,
    },
}

/// A copy on disk.
struct Kept {
    /// The path without its extension.
    stem: PathBuf,
    /// Which change of the file.
    number: u64,
    bytes: u64,
    time: SystemTime,
}

fn failed(e: impl std::fmt::Display) -> StoreError {
    StoreError::Failed(e.to_string())
}

/// `NotFound` for a file that is not there.
fn read(path: &Path) -> Result<Vec<u8>, StoreError> {
    std::fs::read(path).map_err(|e| match e.kind() {
        NotFound => StoreError::NotFound,
        _ => failed(e),
    })
}

fn kind_name(kind: DocKind) -> &'static str {
    match kind {
        DocKind::Workbook => "workbook",
        DocKind::Document => "document",
        DocKind::Deck => "deck",
        _ => "other",
    }
}

fn kind_named(name: &str) -> DocKind {
    match name {
        "workbook" => DocKind::Workbook,
        "document" => DocKind::Document,
        "deck" => DocKind::Deck,
        _ => DocKind::Other,
    }
}

/// Removes a file; one that is not there is fine.
fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != NotFound => Err(e),
        _ => Ok(()),
    }
}

fn bak(stem: &Path) -> PathBuf {
    stem.with_extension("bak")
}

fn json(stem: &Path) -> PathBuf {
    stem.with_extension("json")
}

/// The JSON first: what is left if the second fails is a copy nobody lists.
fn remove_copy(stem: &Path) -> std::io::Result<()> {
    remove(&json(stem))?;
    remove(&bak(stem))
}

/// The copies in a folder, newest first.
fn copies_in(dir: &Path) -> Vec<Kept> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut kept: Vec<Kept> = entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if path.extension()? != "bak" {
                return None;
            }
            let stem = path.with_extension("");
            let number = stem
                .file_name()?
                .to_str()?
                .split('-')
                .next()?
                .parse()
                .ok()?;
            let meta = e.metadata().ok()?;
            let note = std::fs::metadata(json(&stem)).map_or(0, |m| m.len());
            Some(Kept {
                stem,
                number,
                bytes: meta.len() + note,
                time: meta.modified().unwrap_or(UNIX_EPOCH),
            })
        })
        .collect();
    kept.sort_by(|a, b| (b.number, &b.stem).cmp(&(a.number, &a.stem)));
    kept
}

impl Store {
    /// The store in the folder `root`, which is made when the first change is recorded. A
    /// folder that cannot be used makes [`record`](RevisionStore::record) fail, so nothing is
    /// written without a copy.
    pub fn new(
        root: PathBuf,
        limits: Limits,
        is_open: impl Fn(&str) -> bool + Send + Sync + 'static,
    ) -> Store {
        let first = first_here(&root);
        let store = Store {
            root,
            limits,
            is_open: Box::new(is_open),
            total: Mutex::new(None),
            _first: first,
        };
        if store._first.is_some() {
            store.clean();
        }
        store
    }

    fn lock(&self) -> MutexGuard<'_, Option<u64>> {
        self.total.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn folder(&self, key: &str) -> Result<PathBuf, StoreError> {
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(failed("not a store key"));
        }
        Ok(self.root.join(key))
    }

    /// The path of revision `id` without its extension. An id comes back from the page.
    fn stem(&self, key: &str, id: &str) -> Result<PathBuf, StoreError> {
        let fine = |b: u8| b.is_ascii_alphanumeric() || b == b'-';
        if id.is_empty() || !id.bytes().all(fine) {
            return Err(StoreError::NotFound);
        }
        Ok(self.folder(key)?.join(id))
    }

    /// The folders of the files, with their store keys.
    fn folders(&self) -> Vec<(String, PathBuf)> {
        let entries = std::fs::read_dir(&self.root).into_iter().flatten();
        entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
            .collect()
    }

    /// Removes what a crash left: temporary files, and copies without their JSON or the other
    /// way round.
    fn clean(&self) {
        for (_, dir) in self.folders() {
            for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let path = e.path();
                let half = match path.extension().and_then(|x| x.to_str()) {
                    Some("tmp") => true,
                    Some("bak") => !path.with_extension("json").exists(),
                    Some("json") => !path.with_extension("bak").exists(),
                    _ => false,
                };
                if half {
                    if let Err(e) = remove(&path) {
                        tracing::warn!("cannot clean up the undo copies: {e}");
                    }
                }
            }
        }
    }

    fn note(stem: &Path) -> Result<Note, StoreError> {
        serde_json::from_slice(&read(&json(stem))?).map_err(|_| StoreError::Damaged)
    }

    fn copy(stem: &Path, hash: &Hash) -> Result<Vec<u8>, StoreError> {
        let bytes = read(&bak(stem))?;
        if Hash::of(&bytes) != *hash {
            return Err(StoreError::Damaged);
        }
        Ok(bytes)
    }

    /// The file holds the bytes of the copy `id` again, whose hash is `now`: the copy goes. An
    /// undo keeps a copy too, so without this, undoing many changes of a large file would push
    /// out the copies of the changes still to be undone.
    pub fn put_back(&self, key: &str, id: &RevisionId, now: &Hash) {
        let same = self.info(key, id).is_ok_and(|i| i.before_hash == *now);
        if !same {
            return;
        }
        if let Err(e) = self.abandon(key, id) {
            tracing::warn!("cannot remove the copy of an undone change: {e:?}");
        }
    }

    /// Drops copies past the limits. Call it after a change of the file `key` was written.
    pub fn tidy(&self, key: &str) {
        let mut total = self.lock();
        let mut now = total.unwrap_or_else(|| self.count());
        self.trim(key, &mut now);
        *total = Some(now);
    }

    /// The file `key` was just changed, so it counts as open.
    fn trim(&self, key: &str, total: &mut u64) {
        let drop_copy = |k: &Kept, total: &mut u64| match remove_copy(&k.stem) {
            Ok(()) => *total = total.saturating_sub(k.bytes),
            Err(e) => tracing::warn!("cannot remove an old undo copy: {e}"),
        };
        let mut sum = 0;
        for (i, k) in copies_in(&self.root.join(key)).iter().enumerate() {
            sum += k.bytes;
            if i > 0 && (i >= self.limits.copies || sum > self.limits.file_bytes) {
                drop_copy(k, total);
            }
        }
        if *total <= self.limits.total_bytes {
            return;
        }
        // Counted anew: another app may have written here too.
        let mut left = 0;
        let mut spare: Vec<(bool, Kept)> = Vec::new();
        for (k, dir) in self.folders() {
            let open = k == key || (self.is_open)(&k);
            let kept = copies_in(&dir);
            left += kept.iter().map(|k| k.bytes).sum::<u64>();
            spare.extend(kept.into_iter().skip(usize::from(open)).map(|k| (open, k)));
        }
        // Files that are not open first, and the oldest of them first.
        spare.sort_by_key(|(open, k)| (*open, k.time, k.number));
        for (_, k) in &spare {
            if left <= self.limits.total_bytes {
                break;
            }
            drop_copy(k, &mut left);
        }
        *total = left;
    }

    fn count(&self) -> u64 {
        let folders = self.folders();
        let copies = folders.iter().flat_map(|(_, dir)| copies_in(dir));
        copies.map(|k| k.bytes).sum()
    }
}

fn sync(dir: &Path) {
    #[cfg(test)]
    synced::note(dir);
    sync_folder(dir);
}

/// Makes the folder, for this person only, and says whether no other app uses it.
fn first_here(root: &Path) -> Option<File> {
    std::fs::create_dir_all(root).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // The copies must not be easier to read than the files they were made of.
        let _ = std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700));
    }
    let lock = File::create(root.join(".lock")).ok()?;
    match lock.try_lock() {
        Ok(()) => Some(lock),
        Err(TryLockError::WouldBlock | TryLockError::Error(_)) => None,
    }
}

impl RevisionStore for Store {
    fn record(&self, r: NewRevision<'_>) -> Result<Option<RevisionId>, StoreError> {
        let mut total = self.lock();
        let dir = self.folder(r.key)?;
        let first = !dir.is_dir();
        let number = copies_in(&dir).first().map_or(1, |k| k.number + 1);
        let id = format!("{number:08}-{}", uuid::Uuid::new_v4().simple());
        let stem = dir.join(&id);
        let note = Note {
            actor: match r.meta.actor {
                Actor::Agent { run_id, label, .. } => Who::Agent {
                    label: label.clone(),
                    run_id: run_id.clone(),
                },
                _ => Who::Owner,
            },
            before_hash: r.before_hash.to_string(),
            after_hash: r.after_hash.to_string(),
            kind: kind_name(r.kind).into(),
            summary: r.summary,
            tool: r.meta.tool.into(),
            reason: r.meta.reason.map(Into::into),
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
        };
        let note = serde_json::to_vec(&note).map_err(failed)?;
        // Each is written under a temporary name, synced and renamed.
        let written =
            atomic_write(&bak(&stem), r.before).and_then(|()| atomic_write(&json(&stem), &note));
        if let Err(e) = written {
            let _ = remove_copy(&stem);
            return Err(failed(format!("cannot keep a copy to undo with: {e}")));
        }
        // The file changes next. A power loss must not take the copy and leave the change.
        sync(&dir);
        if first {
            sync(&self.root);
        }
        *total = total.map(|n| n + (r.before.len() + note.len()) as u64);
        Ok(Some(RevisionId::new(id)))
    }

    fn abandon(&self, key: &str, id: &RevisionId) -> Result<(), StoreError> {
        let mut total = self.lock();
        let stem = self.stem(key, id.as_str())?;
        remove_copy(&stem).map_err(failed)?;
        *total = None;
        Ok(())
    }

    fn info(&self, key: &str, id: &RevisionId) -> Result<RevisionInfo, StoreError> {
        let _held = self.lock();
        let note = Store::note(&self.stem(key, id.as_str())?)?;
        let hash = |h: &str| h.parse::<Hash>().map_err(|_| StoreError::Damaged);
        let actor = match note.actor {
            Who::Owner => Actor::Owner,
            Who::Agent { label, run_id } => Actor::agent(label, run_id),
        };
        Ok(RevisionInfo::new(
            actor,
            hash(&note.before_hash)?,
            Some(hash(&note.after_hash)?),
            kind_named(&note.kind),
        ))
    }

    fn snapshot(&self, key: &str, id: &RevisionId) -> Result<Vec<u8>, StoreError> {
        let _held = self.lock();
        let stem = self.stem(key, id.as_str())?;
        let hash = Store::note(&stem)?.before_hash;
        Store::copy(&stem, &hash.parse().map_err(|_| StoreError::Damaged)?)
    }

    fn bytes_with_hash(&self, key: &str, hash: &Hash) -> Result<Option<Vec<u8>>, StoreError> {
        let _held = self.lock();
        let text = hash.to_string();
        let mut copies = copies_in(&self.folder(key)?).into_iter();
        // One that cannot be read may have a twin that can.
        Ok(copies.find_map(|k| {
            let note = Store::note(&k.stem).ok()?;
            (note.before_hash == text).then(|| Store::copy(&k.stem, hash).ok())?
        }))
    }

    fn can_amend(&self) -> bool {
        true
    }

    /// The new JSON replaces the old one in one step. The folder is not synced: after a power
    /// loss the old JSON may be back, and undo then refuses the change.
    fn amend(&self, a: Amendment<'_>) -> Result<(), StoreError> {
        let _held = self.lock();
        let stem = self.stem(a.key, a.id.as_str())?;
        let mut note = Store::note(&stem)?;
        if note.after_hash != a.from.to_string() {
            return Err(failed("the change does not end where the typing goes on"));
        }
        // As long as before, so the total stays right.
        note.after_hash = a.after_hash.to_string();
        let note = serde_json::to_vec(&note).map_err(failed)?;
        atomic_write(&json(&stem), &note).map_err(failed)
    }
}

/// The folders synced on a test's thread, with the number of entries they had.
#[cfg(test)]
pub(crate) mod synced {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};

    thread_local! {
        static SYNCED: RefCell<Vec<(PathBuf, usize)>> = const { RefCell::new(Vec::new()) };
    }

    pub(super) fn note(dir: &Path) {
        let entries = std::fs::read_dir(dir).map_or(0, Iterator::count);
        SYNCED.with_borrow_mut(|s| s.push((dir.into(), entries)));
    }

    /// Those since the last call.
    pub(crate) fn take() -> Vec<(PathBuf, usize)> {
        SYNCED.take()
    }
}
