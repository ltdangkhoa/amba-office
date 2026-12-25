//! Notices when another program changes, removes or puts back an open file.
//!
//! A thread asks the disk for each file's version once a second, and at once when the window
//! gets the focus. The studio's own writes are not reported: the session tells about them while
//! it holds the file's lock ([`Watch::intent`], [`Watch::written`], [`Watch::dropped`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use amba_office_session::Version;

const EVERY: Duration = Duration::from_secs(1);
/// A file missing for this long is gone. Programs that save by delete and rename take less.
pub const GONE_AFTER: Duration = Duration::from_millis(900);

/// What the page should hear about a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    Changed(Version),
    Gone,
}

struct Seen {
    /// The version the page knows or was told of. `None`: whatever is there is news.
    known: Option<Version>,
    /// The studio's write that is going on.
    writing: Option<u64>,
    /// Counts what the session told. An answer of the disk from before is worth nothing.
    turn: u64,
    missing_since: Option<Instant>,
    gone: bool,
}

/// The open files and the versions the page knows.
#[derive(Default)]
pub struct Watch {
    files: Mutex<HashMap<PathBuf, Seen>>,
}

impl Watch {
    fn files(&self) -> MutexGuard<'_, HashMap<PathBuf, Seen>> {
        self.files.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn told(&self, path: &Path, f: impl FnOnce(&mut Seen)) {
        if let Some(s) = self.files().get_mut(path) {
            s.turn += 1;
            f(s);
        }
    }

    /// Watches a file the page was shown in `version`. For a file already watched nothing
    /// changes: a newer version is still to be reported.
    pub fn start(&self, path: &Path, version: Version) {
        self.files().entry(path.to_path_buf()).or_insert(Seen {
            known: Some(version),
            writing: None,
            turn: 0,
            missing_since: None,
            gone: false,
        });
    }

    pub fn stop(&self, path: &Path) {
        self.files().remove(path);
    }

    /// The studio starts write `seq`.
    pub fn intent(&self, path: &Path, seq: u64) {
        self.told(path, |s| s.writing = Some(seq));
    }

    /// Write `seq` made the file `version`. One whose start was not heard, because the file was
    /// closed and shown again meanwhile, is news to the page.
    pub fn written(&self, path: &Path, seq: u64, version: Option<Version>) {
        self.told(path, |s| {
            if s.writing.is_some_and(|w| w >= seq) {
                s.known = version;
            }
            s.missing_since = None;
            s.gone = false;
            s.writing = s.writing.filter(|w| *w > seq);
        });
    }

    /// Write `seq` did not happen.
    pub fn dropped(&self, path: &Path, seq: u64) {
        self.told(path, |s| s.writing = s.writing.filter(|w| *w > seq));
    }

    /// Whether a change made on `base` was made on the version the page was last told of. A base
    /// can also name the layout its place was taken from; what the page knows is the file's.
    pub fn knows(&self, path: &Path, base: &Version) -> bool {
        let base = base.file();
        let files = self.files();
        files
            .get(path)
            .is_none_or(|s| s.known.as_ref() == Some(&base))
    }

    /// The next look at the file reports it, whatever is there, and no write is going on.
    pub fn forget(&self, path: &Path) {
        self.told(path, |s| {
            s.known = None;
            s.writing = None;
        });
    }

    /// The open files, each with its turn: take it before asking the disk.
    pub fn turns(&self) -> Vec<(PathBuf, u64)> {
        let files = self.files();
        files.iter().map(|(p, s)| (p.clone(), s.turn)).collect()
    }

    /// The disk answered `now_there` (`None`: no file) to a question asked in `turn`.
    pub fn check(
        &self,
        path: &Path,
        turn: u64,
        now_there: Option<Version>,
        now: Instant,
    ) -> Option<Report> {
        let mut files = self.files();
        let s = files.get_mut(path)?;
        if s.turn != turn || s.writing.is_some() {
            return None;
        }
        let Some(version) = now_there else {
            let since = *s.missing_since.get_or_insert(now);
            if s.gone || now.duration_since(since) < GONE_AFTER {
                return None;
            }
            s.gone = true;
            s.known = None;
            return Some(Report::Gone);
        };
        s.missing_since = None;
        s.gone = false;
        if s.known.as_ref() == Some(&version) {
            return None;
        }
        s.known = Some(version.clone());
        Some(Report::Changed(version))
    }

    /// Asks the disk about every open file.
    pub fn look(&self, now: Instant, mut report: impl FnMut(&Path, Report)) {
        for (path, turn) in self.turns() {
            let there = match Version::of_file(&path) {
                Ok(v) => Some(v),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                // Not known, so nothing to say.
                Err(_) => continue,
            };
            if let Some(r) = self.check(&path, turn, there, now) {
                report(&path, r);
            }
        }
    }

    /// Looks once a second and whenever `wake` gets a message, until its senders are gone.
    pub fn run(&self, wake: &Receiver<()>, mut report: impl FnMut(&Path, Report)) {
        loop {
            match wake.recv_timeout(EVERY) {
                Ok(()) | Err(RecvTimeoutError::Timeout) => self.look(Instant::now(), &mut report),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}
