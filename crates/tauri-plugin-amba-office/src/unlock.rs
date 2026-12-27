//! Files with a password: they open with it, and a save keeps it.
//!
//! The session derives a key from the password and keeps the key in memory. The password itself is
//! overwritten and dropped when the call ends, and the key when the last open file that needs it is
//! closed.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use amba_office::encrypted::Limits;
use amba_office::preview::Cancel;
use amba_office_session::unlock::{self, header_id};
use amba_office_session::SessionError;
use serde::Deserialize;

use crate::error::OfficeError;
use crate::{blocking, App, Office, Result};

/// What the person typed. It has no text of its own, so no log or error can show it.
#[derive(Deserialize)]
pub struct Password(String);

impl From<&str> for Password {
    fn from(typed: &str) -> Password {
        Password(typed.into())
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(…)")
    }
}

impl Drop for Password {
    fn drop(&mut self) {
        let mut typed = std::mem::take(&mut self.0).into_bytes();
        typed.fill(0);
        // Seen as used, so that the zeros are written.
        std::hint::black_box(&typed);
    }
}

/// The keys this app asked the session to keep, by the encryption header they belong to.
#[derive(Default)]
pub struct Keys(Mutex<HashSet<[u8; 32]>>);

impl Keys {
    fn lock(&self) -> MutexGuard<'_, HashSet<[u8; 32]>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the file at `path` was opened with a password a person typed.
    fn opened(&self, path: &Path) -> bool {
        // Most often there is none, and the file is not read.
        !self.lock().is_empty() && header_of(path).is_some_and(|h| self.lock().contains(&h))
    }

    /// Drops the keys that none of the `open` files needs.
    pub fn keep_for(&self, open: impl FnOnce() -> Vec<PathBuf>) {
        let mut keys = self.lock();
        if keys.is_empty() {
            return;
        }
        let needed: HashSet<_> = open().iter().filter_map(|p| header_of(p)).collect();
        keys.retain(|key| {
            let keep = needed.contains(key);
            if !keep {
                unlock::forget(key);
            }
            keep
        });
    }
}

fn header_of(path: &Path) -> Option<[u8; 32]> {
    header_id(&std::fs::read(path).ok()?)
}

/// The passwords that are being tried, by file and the page's number for the try. An entry is made
/// by the try or by its cancelling, whichever comes first.
#[derive(Default)]
pub struct Tries(Mutex<HashMap<(String, u32), Cancel>>);

impl Tries {
    fn lock(&self) -> MutexGuard<'_, HashMap<(String, u32), Cancel>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn token(&self, id: &str, attempt: u32) -> Cancel {
        let mut tries = self.lock();
        tries.entry((id.into(), attempt)).or_default().clone()
    }

    /// Stops every try for the file `id`, which is closed.
    pub fn close(&self, id: &str) {
        self.lock().retain(|(file, _), cancel| {
            if file == id {
                cancel.cancel();
            }
            file != id
        });
    }
}

/// Stops the try `attempt` for the file `id`: now, or as soon as it begins.
pub fn cancel(s: &Office, id: &str, attempt: u32) {
    // A closed file has no tries, and none is noted for it.
    if s.files.target(id).is_ok() {
        s.tries.token(id, attempt).cancel();
    }
}

/// Opens the file `id` with `password`. The code of a refusal says why; its text never has the
/// password.
pub fn unlock_file(s: &Office, id: &str, password: &Password, attempt: u32) -> Result<()> {
    let t = s.files.target(id)?;
    let token = s.tries.token(id, attempt);
    let done = try_file(s, id, &t.path, password, &token);
    s.tries.lock().remove(&(id.into(), attempt));
    done
}

fn try_file(s: &Office, id: &str, path: &Path, password: &Password, token: &Cancel) -> Result<()> {
    let bytes = std::fs::read(path).map_err(|e| OfficeError::failed("read", e.to_string()))?;
    let limits = Limits::default().with_cancel(token.clone());
    // This takes a second for some files. Nothing is locked meanwhile.
    unlock::try_password_with(&bytes, &password.0, &limits).map_err(SessionError::Open)?;
    let Some(header) = header_id(&bytes) else {
        return Ok(());
    };
    let known = !s.keys.lock().insert(header);
    if s.files.target(id).is_err() {
        // Closed meanwhile.
        s.keys.keep_for(|| s.files.paths());
    } else if token.is_cancelled() && !known {
        // Too late to stop, but the person does not want the file open.
        s.keys.lock().remove(&header);
        unlock::forget(&header);
        return Err(OfficeError::failed("crypto_cancelled", "cancelled"));
    }
    Ok(())
}

/// Whether the file `id` was opened with a password a person typed, so a save keeps that. Not said
/// of a workbook that opens without asking.
pub fn has_password(s: &Office, id: &str) -> Result<bool> {
    Ok(s.keys.opened(&s.files.target(id)?.path))
}

#[tauri::command(async, rename = "unlock")]
pub async fn unlock_command(
    app: App<'_>,
    id: String,
    password: Password,
    attempt: u32,
) -> Result<()> {
    blocking(app, move |s| unlock_file(s, &id, &password, attempt)).await
}

/// Stops the try `attempt`, which then fails with `crypto_cancelled`.
#[tauri::command(async, rename = "unlock_cancel")]
pub fn unlock_cancel_command(app: App<'_>, id: String, attempt: u32) {
    cancel(&app, &id, attempt);
}

#[tauri::command(async, rename = "has_password")]
pub async fn has_password_command(app: App<'_>, id: String) -> Result<bool> {
    blocking(app, move |s| has_password(s, &id)).await
}
