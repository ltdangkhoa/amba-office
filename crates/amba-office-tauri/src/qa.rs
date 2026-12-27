//! For the tests in a running app: what they put in the place of a dialog, a browser, another
//! program or the store, and what they read. Debug builds with the feature `qa` only.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use amba_office::numfmt::Locale;
use amba_office_session::{BusyGuard, RevisionStore};
use tauri::Url;

use crate::error::OfficeError;
use crate::files::target_of;
use crate::printing::{self, Job};
use crate::Office;

type Ports = (Arc<dyn RevisionStore>, Arc<dyn BusyGuard>);

/// What the app does in the place of the plugin. Each is asked again on every use.
pub struct Hooks {
    /// The answer of a dialog, which is then not shown; no path for Cancel.
    pub dialog: fn() -> Option<Result<Vec<PathBuf>, String>>,
    /// Whether a link was kept instead of opened.
    pub opened: fn(&Url) -> bool,
    /// The store and the guard of the session.
    pub ports: fn(Arc<dyn RevisionStore>, Arc<dyn BusyGuard>) -> Ports,
    /// The row, the column, the time and the bytes of a tile that was made.
    pub tile: fn(u32, u32, Duration, usize),
}

static HOOKS: OnceLock<Hooks> = OnceLock::new();

/// Call it once, before the plugin is added.
pub fn set(hooks: Hooks) {
    let _ = HOOKS.set(hooks);
}

pub(crate) fn dialog() -> Option<Result<Vec<PathBuf>, OfficeError>> {
    let answer = (HOOKS.get()?.dialog)()?;
    Some(answer.map_err(|e| OfficeError::failed("qa", e)))
}

pub(crate) fn opened(url: &Url) -> bool {
    HOOKS.get().is_some_and(|h| (h.opened)(url))
}

pub(crate) fn ports(store: Arc<dyn RevisionStore>, guard: Arc<dyn BusyGuard>) -> Ports {
    match HOOKS.get() {
        Some(h) => (h.ports)(store, guard),
        None => (store, guard),
    }
}

pub(crate) fn tile(row: u32, col: u32, took: Duration, bytes: usize) {
    if let Some(h) = HOOKS.get() {
        (h.tile)(row, col, took, bytes);
    }
}

/// The PDF of every sheet of an open file, by its own page setup, without a dialog and a file.
pub fn pdf_bytes(office: &Office, id: &str, locale: Locale) -> Result<Vec<u8>, OfficeError> {
    let job = Job {
        locale: Some(locale),
        ..Job::default()
    };
    printing::bytes(office, id, &job).map(|(pdf, _)| pdf)
}

/// The folder of a file's undo copies, below the one of all.
pub fn store_key(path: &Path) -> String {
    target_of(path.into()).store_key.unwrap_or_default()
}
