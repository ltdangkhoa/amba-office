//! One revision for each burst of typing.
//!
//! An editor that saves soon after each key would leave a revision for every key. It gives the
//! writes of one burst the same id instead
//! ([`DocumentOptions::with_burst`](crate::DocumentOptions::with_burst)). The first write records
//! a revision as usual; each later one replaces the file and moves the end of that revision
//! ([`RevisionStore::amend`](crate::RevisionStore::amend)). Undoing the revision then takes back
//! the whole burst, to the bytes from before its first key.
//!
//! A write joins the burst only while the file is byte for byte what the burst wrote last. After
//! anything written in between, by another program or from elsewhere, it starts a new revision, so
//! no foreign change becomes part of the burst. Any other write of a session, an undo and a
//! failed write end the burst, even when they leave the same bytes.
//!
//! The open bursts are kept in memory only. After a restart the next write starts a new revision.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};

use crate::{Hash, RevisionId};

/// The longest id of a burst, bytes.
pub const MAX_BURST_ID: usize = 64;

/// Whether `id` can name a burst: not empty, not too long, and only ASCII letters, digits, `_`,
/// `-` and `.`.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_BURST_ID
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// The open burst of a file.
struct Open {
    burst: String,
    key: String,
    revision: RevisionId,
    /// What its last write left.
    after: Hash,
}

/// By canonical path. One table for the process, like the locks: an undo through one session
/// ends the burst of another.
fn table() -> MutexGuard<'static, HashMap<PathBuf, Open>> {
    static OPEN: LazyLock<Mutex<HashMap<PathBuf, Open>>> = LazyLock::new(Default::default);
    OPEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// The revision of `burst` when it is the open one of `file` and `now` is what it wrote last.
pub(crate) fn revision_of(file: &Path, key: &str, burst: &str, now: Hash) -> Option<RevisionId> {
    let table = table();
    let open = table.get(file)?;
    (open.burst == burst && open.key == key && open.after == now).then(|| open.revision.clone())
}

/// `burst` wrote `after` to `file`, under `revision`. It is the open burst now.
pub(crate) fn wrote(file: &Path, key: &str, burst: &str, revision: &RevisionId, after: Hash) {
    let open = Open {
        burst: burst.to_string(),
        key: key.to_string(),
        revision: revision.clone(),
        after,
    };
    table().insert(file.to_path_buf(), open);
}

/// Ends the open burst of the file at `path` (canonical), if there is one: its next write records
/// a new revision. The session does this itself for its own writes.
#[doc(hidden)]
pub fn end(path: &Path) {
    table().remove(path);
}
