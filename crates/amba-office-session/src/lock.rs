//! One lock per file for the whole process.
//!
//! The locks live in one table for the process, so two parts of an app cannot write the same
//! file unguarded because each made its own. A file is known by its canonical path, so a
//! symlink and its target share a lock. A file that does not exist yet is known by its
//! canonical folder and its name. Two spellings of a missing file's name that the file system
//! treats as equal (`a.xlsx` and `A.XLSX` on some disks) are two locks until the file exists.
//!
//! - A thread may hold the locks of several files at once. Threads that do so must take them in
//!   the same order, as with any lock.
//! - A thread that locks a file it already holds gets [`LockError::SameThread`]. Waiting would
//!   never end.
//! - A panic while a lock is held releases it. Writes are atomic, so the file is whole.

use crate::held::there;
use std::collections::HashMap;
use std::fmt;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

/// Why a file was not locked.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum LockError {
    /// This thread already holds the lock of this file: a bug in the caller.
    SameThread(PathBuf),
    /// Another thread still held the lock when the wait limit was reached.
    TimedOut(PathBuf),
}

impl fmt::Display for LockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LockError::SameThread(p) => {
                write!(f, "this thread already holds the lock of {}", p.display())
            }
            LockError::TimedOut(p) => write!(f, "{} is still being written", p.display()),
        }
    }
}

impl std::error::Error for LockError {}

/// The lock of one file: the thread that holds it, if any.
#[derive(Default)]
struct Slot {
    owner: Mutex<Option<ThreadId>>,
    freed: Condvar,
}

static SLOTS: LazyLock<Mutex<HashMap<PathBuf, Arc<Slot>>>> = LazyLock::new(Default::default);

/// Locks one of this module's own mutexes. No code of a caller runs under them and each update
/// is a single step, so a poisoned one still holds good data.
fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A use of a file's slot, by a holder or a waiter. The last use to end drops the slot from the
/// table. That cannot race: a slot is cloned and released only under the table's lock, so a
/// count of one there means that only the table still has it.
struct Entry {
    key: PathBuf,
    slot: Option<Arc<Slot>>,
}

impl Entry {
    fn of(path: &Path) -> Entry {
        let key = key_of(path);
        let slot = guard(&SLOTS).entry(key.clone()).or_default().clone();
        Entry {
            key,
            slot: Some(slot),
        }
    }

    fn slot(&self) -> &Slot {
        self.slot.as_ref().expect("set until drop")
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        let mut slots = guard(&SLOTS);
        self.slot = None;
        if slots
            .get(&self.key)
            .is_some_and(|s| Arc::strong_count(s) == 1)
        {
            slots.remove(&self.key);
        }
    }
}

/// A held file lock, released on drop. It stays on the thread that took it.
#[must_use = "the file is unlocked when this is dropped"]
pub struct FileLock {
    entry: Entry,
    _this_thread: PhantomData<*const ()>,
}

impl FileLock {
    /// The path by which the file is known here. It stays the same while the file is made or replaced,
    /// when the system may not answer for it.
    pub(crate) fn path(&self) -> &Path {
        &self.entry.key
    }
}

impl fmt::Debug for FileLock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("FileLock").field(&self.entry.key).finish()
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let slot = self.entry.slot();
        *guard(&slot.owner) = None;
        slot.freed.notify_one();
    }
}

/// Locks the file at `path`, waiting for as long as another thread holds it.
pub fn lock(path: &Path) -> Result<FileLock, LockError> {
    acquire(path, None)
}

/// [`lock`], waiting `limit` at most. A zero `limit` does not wait.
pub fn lock_within(path: &Path, limit: Duration) -> Result<FileLock, LockError> {
    acquire(path, Some(limit))
}

/// Whether a thread, this one included, holds the lock of the file at `path` right now. By the
/// time the caller acts on the answer it may have changed.
pub fn is_locked(path: &Path) -> bool {
    let key = key_of(path);
    guard(&SLOTS)
        .get(&key)
        .is_some_and(|s| guard(&s.owner).is_some())
}

fn acquire(path: &Path, limit: Option<Duration>) -> Result<FileLock, LockError> {
    // A limit too long for the clock is no limit.
    let deadline = limit.and_then(|l| Instant::now().checked_add(l));
    let entry = Entry::of(path);
    let me = std::thread::current().id();
    {
        let slot = entry.slot();
        let mut owner = guard(&slot.owner);
        if *owner == Some(me) {
            return Err(LockError::SameThread(entry.key.clone()));
        }
        while owner.is_some() {
            owner = match deadline {
                None => slot.freed.wait(owner).unwrap_or_else(|e| e.into_inner()),
                Some(end) => {
                    let left = end.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        return Err(LockError::TimedOut(entry.key.clone()));
                    }
                    slot.freed
                        .wait_timeout(owner, left)
                        .unwrap_or_else(|e| e.into_inner())
                        .0
                }
            };
        }
        *owner = Some(me);
    }
    Ok(FileLock {
        entry,
        _this_thread: PhantomData,
    })
}

/// The canonical path. For a file that does not exist: its nearest existing folder, canonical,
/// and the rest of the path, so the key stays the same once the file is created.
fn key_of(path: &Path) -> PathBuf {
    if let Ok(p) = there(|| path.canonicalize()) {
        return p;
    }
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    for dir in full.ancestors().skip(1) {
        if let (Ok(base), Ok(rest)) = (dir.canonicalize(), full.strip_prefix(dir)) {
            return base.join(rest);
        }
    }
    full
}

#[cfg(test)]
#[path = "lock_tests.rs"]
mod tests;
