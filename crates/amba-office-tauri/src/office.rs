//! The open files with what reads, writes and watches them, and the threads that tell the page.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use amba_office::numfmt::Locale;
use amba_office_session::{Limits, Session, SessionEvent, SheetInfo, Target};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime, State, Webview};

use crate::edits::{self, Close, Writes};
use crate::error::OfficeError;
use crate::files::{self, FileInfo, Files};
use crate::open_path::Allow;
use crate::pages::{Page, Pages};
use crate::store::{self, Store};
use crate::watch::{Report, Watch};
use crate::{ports, region, unlock};

pub(crate) type Result<T> = std::result::Result<T, OfficeError>;

/// The open files of the app. [`OfficeExt::office`] has it once the plugin is there.
pub struct Office {
    pub(crate) files: Arc<Files>,
    pub(crate) pages: Pages,
    pub(crate) session: Session,
    pub(crate) store: Arc<Store>,
    pub(crate) watch: Arc<Watch>,
    pub(crate) writes: Writes,
    /// Of the files opened with a password.
    pub(crate) keys: unlock::Keys,
    /// Passwords that are being tried.
    pub(crate) tries: unlock::Tries,
    /// Which paths the page may open; `None`: no path.
    pub(crate) allow: Option<Allow>,
    /// The network shares of the folders that the app allows.
    pub(crate) shares: Vec<String>,
    /// The language and the signs of a call that does not say them: the app's choice, or the
    /// computer's, which is asked when it is first needed.
    pub(crate) usual: OnceLock<Locale>,
    /// The app chose the encoding of text files that do not tell theirs.
    pub(crate) legacy_text: bool,
    /// Wakes the watcher.
    wake: Sender<()>,
}

/// What the threads of the plugin listen to.
pub(crate) struct Signals {
    pub(crate) wake: Receiver<()>,
    pub(crate) events: Receiver<SessionEvent>,
}

impl Office {
    /// Keeps the undo copies in `revisions` and shows files within `shown`.
    pub(crate) fn limited(
        revisions: PathBuf,
        keep: store::Limits,
        shown: Limits,
    ) -> (Office, Signals) {
        let (files, watch) = (Arc::new(Files::default()), Arc::new(Watch::default()));
        let (wake, on_wake) = channel();
        let (to_page, events) = channel();
        let open = Arc::clone(&files);
        let store = Arc::new(Store::new(revisions, keep, move |key| open.has_key(key)));
        let sink = ports::Sink {
            watch: Arc::clone(&watch),
            to_page,
        };
        let limits = shown.with_edit_cells(edits::MAX_CELLS);
        let office = Office {
            session: Session::new(ports::ports(store.clone(), sink), limits),
            store,
            files,
            pages: Pages::default(),
            watch,
            writes: Writes::default(),
            keys: unlock::Keys::default(),
            tries: unlock::Tries::default(),
            allow: None,
            shares: Vec::new(),
            usual: OnceLock::new(),
            legacy_text: false,
            wake,
        };
        let signals = Signals {
            wake: on_wake,
            events,
        };
        (office, signals)
    }

    /// Looks for changes of other programs now.
    pub(crate) fn look_now(&self) {
        // No watcher: the app is closing.
        let _ = self.wake.send(());
    }

    /// Drops what is kept in memory of a file nobody shows any more.
    pub(crate) fn forget(&self, t: &Target) {
        self.watch.stop(&t.path);
        self.session.cancel_reads(t);
        self.session.close(t);
    }

    /// `said`, or the usual one. The first time it may take a moment, so not on the main thread.
    pub(crate) fn locale(&self, said: Option<Locale>) -> Locale {
        said.unwrap_or_else(|| *self.usual.get_or_init(region::system_locale))
    }

    /// [`forget`](Office::forget), for a read that began while the file was open, unless the file is
    /// open again.
    pub(crate) fn forget_closed(&self, t: &Target) {
        let _one = self.files.changing();
        if self.files.readers(&t.path).is_none() {
            self.forget(t);
        }
    }

    /// Drops all that is kept of the files no page has any more.
    fn drop_unused(&self) {
        let ids: Vec<String> = {
            let _one = self.files.changing();
            let unused = self.files.take_unused();
            for (id, t) in &unused {
                self.tries.close(id);
                self.forget(t);
            }
            unused.into_iter().map(|(id, _)| id).collect()
        };
        if !ids.is_empty() {
            self.keys.closed(&self.files, &ids);
        }
    }

    /// Closes the file `id` for `page`. It stays open for the others that have it.
    pub(crate) fn close_for(&self, page: &Page, id: &str) {
        self.tries.close_for(id, &page.label);
        self.files.leave(id, &page.label);
        self.drop_unused();
    }

    /// Closes the file for all.
    #[cfg(test)]
    pub(crate) fn close(&self, id: &str) {
        self.files.drop_all(id);
        self.drop_unused();
    }

    /// The webview `label` begins to show a page. The one before gives back what it had.
    pub(crate) fn page_loads(self: &Arc<Self>, label: &str, window: &str) {
        if self.pages.loads(label, window) {
            self.pages_gone(&[label.into()], true);
        }
    }

    /// The window `label` is gone with its pages.
    pub(crate) fn window_gone(self: &Arc<Self>, label: &str) {
        let gone = self.pages.gone_with(label);
        self.pages_gone(&gone, false);
    }

    fn pages_gone(self: &Arc<Self>, pages: &[String], stays: bool) {
        for page in pages {
            self.files.leave_all(page, stays);
            self.tries.page_gone(page);
        }
        // This is the main thread, and a file that is being opened may read the disk.
        let office = Arc::clone(self);
        let thread = std::thread::Builder::new().name("closed".into());
        if thread.spawn(move || office.drop_unused()).is_err() {
            self.drop_unused();
        }
    }

    /// The file `info`, just opened, belongs to `page`.
    pub(crate) fn hold(&self, page: &Page, info: FileInfo) -> Result<FileInfo> {
        let hold = || self.files.hold(&info.id, &page.label);
        if self.pages.while_there(page, hold) {
            return Ok(info);
        }
        self.files.drop_opening(&info.id);
        self.drop_unused();
        Err(files::closed())
    }

    /// Opens files that the app itself chose, such as those of its command line. Give the answer to the
    /// page: it names the files by their ids. This reads the disk, so call it off the main thread.
    ///
    /// The files are for every page that is told the ids, and each is closed when the last page that
    /// used it closed it or is gone. An app with several windows uses [`open_for`](Office::open_for).
    pub fn open(&self, paths: &[PathBuf]) -> OpenedFiles {
        self.open_with(paths, |info| {
            self.files.give(&info.id);
            Ok(info)
        })
    }

    /// [`open`](Office::open) for the page that `webview` shows, and for no other. A page that is
    /// loaded again gives them back, so open them in a command that the page calls when it starts.
    ///
    /// A window is a webview too: `office.open_for(window.as_ref(), &paths)`.
    pub fn open_for<R: Runtime>(&self, webview: &Webview<R>, paths: &[PathBuf]) -> OpenedFiles {
        self.open_on(&self.pages.of(webview), paths)
    }

    pub(crate) fn open_on(&self, page: &Page, paths: &[PathBuf]) -> OpenedFiles {
        self.open_with(paths, |info| self.hold(page, info))
    }

    fn open_with(
        &self,
        paths: &[PathBuf],
        whose: impl Fn(FileInfo) -> Result<FileInfo>,
    ) -> OpenedFiles {
        let mut out = OpenedFiles::default();
        for path in paths {
            match self.files.add(path).and_then(&whose) {
                Ok(info) => out.files.push(info),
                Err(error) => out.failed.push(FailedFile {
                    name: files::name_of(Some(path)),
                    error,
                }),
            }
        }
        out
    }

    /// What a window does at `now` that was `asked` to close. `answer`: the page's, whether all that was
    /// typed is saved; `None` while it has not said.
    pub fn may_close(&self, answer: Option<bool>, asked: Instant, now: Instant) -> Close {
        self.writes.may_close(answer, asked, now)
    }
}

/// The files that were chosen: those that open, and those that do not.
#[derive(Debug, Default, Serialize)]
#[non_exhaustive]
pub struct OpenedFiles {
    pub files: Vec<FileInfo>,
    pub failed: Vec<FailedFile>,
}

/// A file that does not open.
#[derive(Debug, Serialize)]
#[non_exhaustive]
pub struct FailedFile {
    pub name: String,
    pub error: OfficeError,
}

/// Gives the [`Office`] of an app, a window or a webview.
pub trait OfficeExt<R: Runtime> {
    /// Panics when the app does not have the plugin.
    fn office(&self) -> Arc<Office>;
}

impl<R: Runtime, T: Manager<R>> OfficeExt<R> for T {
    fn office(&self) -> Arc<Office> {
        Arc::clone(&self.state::<Arc<Office>>())
    }
}

pub(crate) type App<'a> = State<'a, Arc<Office>>;

/// Runs `f` on a thread that may block.
pub(crate) async fn blocking<T: Send + 'static>(
    app: App<'_>,
    f: impl FnOnce(&Office) -> Result<T> + Send + 'static,
) -> Result<T> {
    let office = Arc::clone(&app);
    let done = tauri::async_runtime::spawn_blocking(move || f(&office)).await;
    done.unwrap_or_else(|e| Err(OfficeError::failed("internal", e.to_string())))
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SheetComplete {
    id: String,
    sheet_index: u32,
    file_version: String,
    layout: Option<Box<SheetInfo>>,
    error: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct FileEvent {
    id: String,
    /// Left out when the file is gone.
    #[serde(skip_serializing_if = "Option::is_none")]
    file_version: Option<String>,
}

/// Tells the pages in the webviews `pages`.
pub(crate) fn tell<R: Runtime, T: Serialize + Clone>(
    app: &AppHandle<R>,
    pages: &[String],
    event: &str,
    payload: T,
) {
    for page in pages {
        if let Err(e) = app.emit_to(page.as_str(), event, payload.clone()) {
            tracing::warn!("cannot tell the page {event}: {e}");
        }
    }
}

/// Hands what the session and the watcher say to the page.
pub(crate) fn listen<R: Runtime>(
    app: &AppHandle<R>,
    office: &Arc<Office>,
    signals: Signals,
) -> std::io::Result<()> {
    let Signals { wake, events } = signals;
    let (page, s) = (app.clone(), Arc::clone(office));
    let sheets = move || {
        for event in events {
            let SessionEvent::SheetReady {
                path,
                version,
                sheet,
                layout,
                ..
            } = event
            else {
                continue;
            };
            let Some((id, pages)) = s.files.readers(&path) else {
                continue;
            };
            let (layout, error) = match layout {
                Ok(layout) => (Some(layout), None),
                Err(e) => (None, Some(e.to_string())),
            };
            let done = SheetComplete {
                id,
                sheet_index: sheet,
                file_version: version.to_string(),
                layout,
                error,
            };
            tell(&page, &pages, "amba-office://sheet-complete", done);
        }
    };
    let (page, s) = (app.clone(), Arc::clone(office));
    let report = move |path: &Path, report: Report| {
        let Some((id, pages)) = s.files.readers(path) else {
            return;
        };
        let (event, version) = match report {
            Report::Changed(v) => ("amba-office://file-changed", Some(v.to_string())),
            Report::Gone => ("amba-office://file-gone", None),
        };
        let file_version = version;
        tell(&page, &pages, event, FileEvent { id, file_version });
    };
    let watch = Arc::clone(&office.watch);
    let thread = |name: &str| std::thread::Builder::new().name(name.into());
    thread("sheets").spawn(sheets)?;
    thread("watch").spawn(move || watch.run(&wake, report))?;
    Ok(())
}
