//! Reads and edits in memory that can be given up: a [`Stop`] carries a deadline, a [`Cancel`] token or both, and
//! [`Stop::run`] makes the reading and layout done by a closure end soon once either says so.
//!
//! The long loops look at it: between the elements of an XML part, the blocks and table rows of a
//! Word file, its pages, the slides of a deck, the rows of a sheet and the formulas of a workbook.
//! What was done until then is dropped. It holds for the calling thread, and for work that gives a
//! result and changes nothing outside: [`crate::edit::edit_xlsx_bytes`] and
//! [`crate::gate::verify_xlsx_edit`] are such, as they take bytes and give bytes or a report. A write
//! to a file is not.
//!
//! ```
//! use amba_office::preview::Cancel;
//! use amba_office::stop::{Stop, Stopped};
//!
//! let cancel = Cancel::new();
//! let stop = Stop::new().with_cancel(cancel.clone());
//! assert_eq!(stop.run(|| 1), Ok(1));
//! cancel.cancel();
//! assert_eq!(stop.run(|| 1), Err(Stopped::Cancelled));
//! ```

use std::time::Instant;

use crate::preview::{guard, Cancel};

/// When to give up a read.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Stop {
    /// The time after which it is given up.
    pub deadline: Option<Instant>,
    /// The token that gives it up.
    pub cancel: Option<Cancel>,
}

/// Why a read was given up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Stopped {
    /// Its token was cancelled.
    Cancelled,
    /// Its deadline passed.
    TimedOut,
}

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Stopped::Cancelled => "it was cancelled",
            Stopped::TimedOut => "it took too long",
        })
    }
}

impl std::error::Error for Stopped {}

/// Whether the [`Stop`] this thread runs in says to stop: what a cache asks before it keeps what
/// was read. Outside of one it never does.
pub fn stopped() -> Result<(), Stopped> {
    match guard::Scope::now() {
        t if t.cancelled => Err(Stopped::Cancelled),
        t if t.timed_out => Err(Stopped::TimedOut),
        _ => Ok(()),
    }
}

impl Stop {
    /// Never stops.
    pub fn new() -> Stop {
        Stop::default()
    }

    /// Stops at `deadline`.
    pub fn with_deadline(mut self, deadline: Instant) -> Stop {
        self.deadline = Some(deadline);
        self
    }

    /// Stops once `cancel` is cancelled.
    pub fn with_cancel(mut self, cancel: Cancel) -> Stop {
        self.cancel = Some(cancel);
        self
    }

    /// Whether it is time to stop.
    pub fn check(&self) -> Result<(), Stopped> {
        if self.cancel.as_ref().is_some_and(Cancel::is_cancelled) {
            Err(Stopped::Cancelled)
        } else if self.deadline.is_some_and(|d| Instant::now() >= d) {
            Err(Stopped::TimedOut)
        } else {
            Ok(())
        }
    }

    /// Runs `read` on this thread. What it answers is dropped when it was time to stop before it
    /// ended, as it may be a part only.
    pub fn run<T>(&self, read: impl FnOnce() -> T) -> Result<T, Stopped> {
        self.check()?;
        let flag = self.cancel.as_ref().map(|c| c.0.clone());
        let scope = guard::Scope::stoppable(self.deadline, flag);
        let out = read();
        let stopped = stopped();
        drop(scope);
        stopped.map(|()| out)
    }
}

#[cfg(test)]
#[path = "stop_tests.rs"]
mod tests;
