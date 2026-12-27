//! The reads that are going on, so that those of a file nobody shows any more end soon, and the
//! deadline of each.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use amba_office::preview::Cancel;
use amba_office::stop::{stopped, Stop, Stopped};

use crate::{Limits, Session, SessionError, Target};

/// The reads of a session.
#[derive(Clone, Default)]
pub(crate) struct Reads(Arc<Mutex<Vec<(PathBuf, Cancel)>>>);

/// A read, from the moment it is asked for: one that waits for a thread or for another read is
/// cancelled too.
pub(crate) struct Reading {
    all: Reads,
    cancel: Cancel,
    limits: Limits,
}

fn error(why: Stopped) -> SessionError {
    match why {
        Stopped::Cancelled => SessionError::Cancelled,
        Stopped::TimedOut => {
            SessionError::invalid("read_timeout", "reading the file took too long")
        }
    }
}

/// An error when the read this thread does is given up: asked before a cache keeps the result.
pub(crate) fn go_on() -> Result<(), SessionError> {
    stopped().map_err(error)
}

impl Reads {
    fn list(&self) -> MutexGuard<'_, Vec<(PathBuf, Cancel)>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn cancel(&self, path: &Path) {
        for (_, cancel) in self.list().iter().filter(|(p, _)| p == path) {
            cancel.cancel();
        }
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        // Tokens are equal when they are clones.
        self.all.list().retain(|(_, c)| *c != self.cancel);
    }
}

impl Reading {
    /// Runs `read`, which only reads, until it is given up.
    pub(crate) fn run<T>(
        &self,
        read: impl FnOnce() -> Result<T, SessionError>,
    ) -> Result<T, SessionError> {
        let mut stop = Stop::new().with_cancel(self.cancel.clone());
        stop.deadline = self
            .limits
            .read_time
            .and_then(|time| Instant::now().checked_add(time));
        stop.run(read).map_err(error)?
    }
}

impl Session {
    /// Notes a read of the file at `path` that begins.
    pub(crate) fn reading(&self, path: &Path) -> Reading {
        let cancel = Cancel::new();
        let all = self.reads().clone();
        all.list().push((path.to_path_buf(), cancel.clone()));
        Reading {
            all,
            cancel,
            limits: self.limits().clone(),
        }
    }

    /// Ends the reads of a file that are going on, for when its last viewer is gone: those of
    /// [`document_layout`](Session::document_layout), [`deck_layout`](Session::deck_layout),
    /// [`layout`](Session::layout) and what goes with them, also on the threads that read the rest.
    /// They answer [`SessionError::Cancelled`] soon and keep nothing. Writes are not touched, and a
    /// read that begins later is a new one. Call [`close`](Session::close) after it, which drops
    /// what is kept and does not end reads by itself.
    pub fn cancel_reads(&self, t: &Target) {
        self.reads().cancel(&t.path);
    }
}

#[cfg(test)]
#[path = "reads_tests.rs"]
mod tests;
