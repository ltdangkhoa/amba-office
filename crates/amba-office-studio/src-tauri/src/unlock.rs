//! Files with a password: an `.xls` is opened with it, other files say that this is not possible.
//!
//! The session derives a key from the password and keeps the key in memory. The password itself is
//! dropped when the call ends, and the key when the last open file that needs it is closed.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use amba_office::offcrypto::header_id;
use amba_office_session::{unlock, SessionError};
use serde::Deserialize;

use crate::error::StudioError;
use crate::{blocking, App, Result, Studio};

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

/// The keys this app asked the session to keep, by the encryption header they belong to.
#[derive(Default)]
pub struct Keys(Mutex<HashSet<[u8; 32]>>);

impl Keys {
    /// Drops the keys that none of the `open` files needs.
    pub fn keep_for(&self, open: impl FnOnce() -> Vec<PathBuf>) {
        let mut keys = self.0.lock().unwrap_or_else(PoisonError::into_inner);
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

/// Opens the file `id` with `password`. The code of a refusal says why; its text never has the
/// password.
pub fn unlock_file(s: &Studio, id: &str, password: &Password) -> Result<()> {
    let t = s.files.target(id)?;
    let bytes = std::fs::read(&t.path).map_err(|e| StudioError::failed("read", e.to_string()))?;
    // Held until the key is noted, so a file that closes meanwhile does not miss it.
    let mut keys = s.keys.0.lock().unwrap_or_else(PoisonError::into_inner);
    unlock::try_password(&bytes, &password.0).map_err(SessionError::Open)?;
    keys.extend(header_id(&bytes));
    drop(keys);
    if s.files.target(id).is_err() {
        // Closed meanwhile.
        s.keys.keep_for(|| s.files.paths());
    }
    Ok(())
}

#[tauri::command(async)]
pub async fn studio_unlock(app: App<'_>, id: String, password: Password) -> Result<()> {
    blocking(app, move |s| unlock_file(s, &id, &password)).await
}
