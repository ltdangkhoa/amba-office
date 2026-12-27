//! The reads that are going on, so that those of a file nobody shows any more end soon, and the
//! deadline of each.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use amba_office::preview::Cancel;
use amba_office::stop::{stopped, Stop, Stopped};

use crate::{Limits, Session, SessionError, Target};

/// The reads of a session.
#[derive(Clone, Default)]
pub(crate) struct Reads(Arc<Mutex<Vec<Noted>>>);

/// A read that is going on. Those of one search share its token, so each has a number.
struct Noted {
    number: u64,
    path: PathBuf,
    cancel: Cancel,
}

/// When the read this thread does is to be given up, for a reader that takes it as a limit.
pub(crate) type Deadline = Option<Instant>;

/// A read, from the moment it is asked for: one that waits for a thread or for another read is
/// cancelled too.
pub(crate) struct Reading {
    all: Reads,
    number: u64,
    cancel: Cancel,
    limits: Limits,
}

fn error(why: Stopped) -> SessionError {
    match why {
        Stopped::TimedOut => {
            SessionError::invalid("read_timeout", "reading the file took too long")
        }
        _ => SessionError::Cancelled,
    }
}

/// An error when the read this thread does is given up: asked before a cache keeps the result.
pub(crate) fn go_on() -> Result<(), SessionError> {
    stopped().map_err(error)
}

impl Reads {
    fn list(&self) -> MutexGuard<'_, Vec<Noted>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn cancel(&self, path: &Path) {
        for read in self.list().iter().filter(|r| r.path == path) {
            read.cancel.cancel();
        }
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.all.list().retain(|r| r.number != self.number);
    }
}

impl Reading {
    /// Runs `read`, which only reads, until it is given up.
    pub(crate) fn run<T>(
        &self,
        read: impl FnOnce() -> Result<T, SessionError>,
    ) -> Result<T, SessionError> {
        self.run_until(|_| read())
    }

    /// [`run`](Reading::run) of a reader that is also told when its time is over.
    pub(crate) fn run_until<T>(
        &self,
        read: impl FnOnce(Deadline) -> Result<T, SessionError>,
    ) -> Result<T, SessionError> {
        let mut stop = Stop::new().with_cancel(self.cancel.clone());
        stop.deadline = self
            .limits
            .read_time
            .and_then(|time| Instant::now().checked_add(time));
        stop.run(|| read(stop.deadline)).map_err(error)?
    }
}

impl Session {
    /// Notes a read of the file at `path` that begins.
    pub(crate) fn reading(&self, path: &Path) -> Reading {
        self.reading_with(path, Cancel::new())
    }

    /// [`reading`](Session::reading) that `cancel` gives up too.
    pub(crate) fn reading_with(&self, path: &Path, cancel: Cancel) -> Reading {
        let all = self.reads().clone();
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        all.list().push(Noted {
            number,
            path: path.to_path_buf(),
            cancel: cancel.clone(),
        });
        Reading {
            all,
            number,
            cancel,
            limits: self.limits().clone(),
        }
    }

    /// Ends the reads of a file that are going on, for when its last viewer is gone: those of
    /// [`document_layout`](Session::document_layout), [`deck_layout`](Session::deck_layout),
    /// [`layout`](Session::layout), [`charts`](Session::charts), [`find`](Session::find),
    /// [`with_workbook`](Session::with_workbook) and what goes with them, also on the threads that
    /// read the rest. They answer [`SessionError::Cancelled`] soon and keep nothing, and no
    /// [`SheetReady`](crate::SessionEvent::SheetReady) comes of them. Writes and what they read are
    /// not touched, nor is a PDF that is being made, and a read that begins later is a new one. Call
    /// [`close`](Session::close) after it, which drops what is kept and does not end reads by itself.
    pub fn cancel_reads(&self, t: &Target) {
        self.reads().cancel(&t.path);
        // After it: a layout asked for from here on finds no head whose read was given up.
        self.views().drop_heads(&t.path);
    }
}

#[cfg(test)]
#[path = "reads_tests.rs"]
mod tests;
