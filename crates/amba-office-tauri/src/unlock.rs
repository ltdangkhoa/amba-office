//! Files with a password: they open with it, and a save keeps it.
//!
//! The session derives a key from the password and keeps the key in memory. The password itself is
//! overwritten and dropped when the call ends, and the key when the last open file that needs it is
//! closed.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use amba_office::preview::Cancel;
use amba_office_session::unlock::{self, header_id, Limits};
use amba_office_session::SessionError;
use serde::Deserialize;

use crate::error::OfficeError;
use crate::files::Files;
use crate::pages::Page;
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
pub struct Keys(Mutex<Known>);

#[derive(Default)]
struct Known {
    keys: HashSet<[u8; 32]>,
    /// The header of an open file that needs one of the keys, by its id. The file itself may be out of
    /// reach for a moment when another one is closed.
    files: HashMap<String, [u8; 32]>,
}

impl Known {
    /// Notes that the file `id` needs `key`, unless it is closed: then nobody would take the note away.
    fn note(&mut self, open: &Files, id: &str, key: [u8; 32]) {
        if open.target(id).is_ok() {
            self.files.insert(id.into(), key);
        }
    }

    fn unused(&self) -> HashSet<[u8; 32]> {
        let used: HashSet<_> = self.files.values().copied().collect();
        self.keys.difference(&used).copied().collect()
    }
}

impl Keys {
    fn lock(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the file `id` at `path` was opened with a password a person typed.
    fn opened(&self, open: &Files, id: &str, path: &Path) -> bool {
        // Most often there is none, and the file is not read.
        if self.lock().keys.is_empty() {
            return false;
        }
        let header = header_of(path);
        let mut known = self.lock();
        match header {
            Ok(Some(key)) if known.keys.contains(&key) => {
                known.note(open, id, key);
                true
            }
            Ok(_) => {
                known.files.remove(id);
                false
            }
            Err(_) => known.files.contains_key(id),
        }
    }

    /// Keeps `key`, which opened the file `id`. False when the person cancelled and no other file needs it.
    fn keep(&self, open: &Files, id: &str, key: [u8; 32], token: &Cancel) -> bool {
        let mut known = self.lock();
        if token.is_cancelled() && !known.keys.contains(&key) {
            unlock::forget(&key);
            return false;
        }
        known.keys.insert(key);
        known.note(open, id, key);
        true
    }

    /// The files `ids` are closed: drops the keys that no `open` file needs. A file is read only when
    /// a key would go and it is not known which one the file needs, with nothing locked. When it cannot
    /// be read the keys stay until the next file is closed.
    pub fn closed(&self, open: &Files, ids: &[String]) {
        let unused = {
            let mut known = self.lock();
            known.files.retain(|id, _| !ids.contains(id));
            known.unused()
        };
        if unused.is_empty() {
            return;
        }
        let mut all_read = true;
        for (id, path) in open.list() {
            if self.lock().files.contains_key(&id) {
                continue;
            }
            match header_of(&path) {
                Ok(Some(key)) if unused.contains(&key) => self.lock().note(open, &id, key),
                Ok(_) => {}
                Err(_) => all_read = false,
            }
        }
        if !all_read {
            return;
        }
        let mut known = self.lock();
        for key in known.unused().intersection(&unused) {
            known.keys.remove(key);
            unlock::forget(key);
        }
    }
}

/// The encryption header of the file at `path`; of another file only the start is read.
fn header_of(path: &Path) -> std::io::Result<Option<[u8; 32]>> {
    // How every file that can have a password begins.
    const COMPOUND: [u8; 4] = [0xD0, 0xCF, 0x11, 0xE0];
    let mut bytes = Vec::new();
    let mut file = File::open(path)?;
    file.by_ref().take(4).read_to_end(&mut bytes)?;
    if bytes != COMPOUND {
        return Ok(None);
    }
    file.read_to_end(&mut bytes)?;
    Ok(header_id(&bytes))
}

/// A try to open a file: the page's number for it, and the page.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Attempt {
    page: String,
    number: u32,
}

impl Attempt {
    fn of(page: &Page, number: u32) -> Attempt {
        let page = page.label.clone();
        Attempt { page, number }
    }
}

#[cfg(test)]
impl From<u32> for Attempt {
    fn from(number: u32) -> Attempt {
        let page = String::new();
        Attempt { page, number }
    }
}

/// The passwords that are being tried, by file. An entry is made by the try or by its cancelling,
/// whichever comes first.
#[derive(Default)]
pub struct Tries(Mutex<HashMap<(String, Attempt), Cancel>>);

impl Tries {
    fn lock(&self) -> MutexGuard<'_, HashMap<(String, Attempt), Cancel>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn token(&self, id: &str, attempt: &Attempt) -> Cancel {
        let mut tries = self.lock();
        tries
            .entry((id.into(), attempt.clone()))
            .or_default()
            .clone()
    }

    fn stop(&self, which: impl Fn(&str, &str) -> bool) {
        self.lock().retain(|(file, attempt), cancel| {
            let stop = which(file, &attempt.page);
            if stop {
                cancel.cancel();
            }
            !stop
        });
    }

    /// Whether there is a try for the file `id`.
    #[cfg(test)]
    pub fn has(&self, id: &str) -> bool {
        self.lock().keys().any(|(file, _)| file == id)
    }

    /// Stops every try for the file `id`, which is closed.
    pub fn close(&self, id: &str) {
        self.stop(|file, _| file == id);
    }

    /// Stops the tries of `page` for the file `id`.
    pub fn close_for(&self, id: &str, page: &str) {
        self.stop(|file, by| file == id && by == page);
    }

    /// Stops all tries of `page`, which is gone.
    pub fn page_gone(&self, page: &str) {
        self.stop(|_, by| by == page);
    }
}

/// Stops the try `attempt` for the file `id`: now, or as soon as it begins.
pub fn cancel(s: &Office, id: &str, attempt: impl Into<Attempt>) {
    // A closed file has no tries, and none is noted for it.
    if s.files.target(id).is_ok() {
        s.tries.token(id, &attempt.into()).cancel();
    }
}

/// Opens the file `id` with `password`. The code of a refusal says why; its text never has the
/// password.
pub fn unlock_file(
    s: &Office,
    id: &str,
    password: &Password,
    attempt: impl Into<Attempt>,
) -> Result<()> {
    let attempt = attempt.into();
    let t = s.files.target(id)?;
    let token = s.tries.token(id, &attempt);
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
    if !s.keys.keep(&s.files, id, header, token) {
        // Too late to stop, but the person does not want the file open.
        return Err(OfficeError::failed("crypto_cancelled", "cancelled"));
    }
    if s.files.target(id).is_err() {
        // Closed meanwhile.
        s.keys.closed(&s.files, &[]);
    }
    Ok(())
}

/// Whether the file `id` was opened with a password a person typed, so a save keeps that. Not said
/// of a workbook that opens without asking.
pub fn has_password(s: &Office, id: &str) -> Result<bool> {
    let path = s.files.target(id)?.path;
    Ok(s.keys.opened(&s.files, id, &path))
}

#[tauri::command(async, rename = "unlock")]
pub async fn unlock_command(
    app: App<'_>,
    page: Page,
    id: String,
    password: Password,
    attempt: u32,
) -> Result<()> {
    let attempt = Attempt::of(&page, attempt);
    blocking(app, move |s| unlock_file(s, &id, &password, attempt)).await
}

/// Stops the try `attempt`, which then fails with `crypto_cancelled`.
#[tauri::command(async, rename = "unlock_cancel")]
pub fn unlock_cancel_command(app: App<'_>, page: Page, id: String, attempt: u32) {
    if app.files.may_use(&id, &page.label) {
        cancel(&app, &id, Attempt::of(&page, attempt));
    }
}

#[tauri::command(async, rename = "has_password")]
pub async fn has_password_command(app: App<'_>, id: String) -> Result<bool> {
    blocking(app, move |s| has_password(s, &id)).await
}
