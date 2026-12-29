//! The preview's deadline, cancel token, XML depth cap and fixed date, seen by the readers
//! and layout loops of the calling thread while a preview call runs.
//!
//! A preview call enters a [`Scope`]; the XML parser, the Word flow, the slide loop, the
//! worksheet reader and the binary converters call [`expired`] between elements, paragraphs,
//! slides, rows and records, and stop early (as if truncated) once it is true: the deadline
//! passed or the call's [`Cancel`](super::Cancel) token was cancelled. The preview then sees
//! the trip and returns `Error::Timeout` or `Error::Cancelled`, never the partial result.
//! Other readers open one with [`Scope::stoppable`] ([`crate::stop`]): it stops the same loops
//! and changes nothing else. Outside a scope nothing is set and the checks cost one
//! thread-local read. No thread is created.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Copy, Default)]
struct State {
    deadline: Option<Instant>,
    max_xml_depth: Option<usize>,
    timed_out: bool,
    cancelled: bool,
    too_deep: bool,
    /// Whether a cancel token is set ([`CANCEL`]); spares the `RefCell` borrow when not.
    has_cancel: bool,
}

thread_local! {
    static STATE: Cell<State> = const {
        Cell::new(State {
            deadline: None,
            max_xml_depth: None,
            timed_out: false,
            cancelled: false,
            too_deep: false,
            has_cancel: false,
        })
    };
    /// The current scope's cancel flag.
    static CANCEL: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// The date a preview takes as today (print headers' `&D`, conditional formats'
/// `timePeriod` rules): fixed, so a preview never reads the clock or the time zone.
pub(crate) fn today() -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(2000, 1, 1).unwrap_or_default()
}

/// What tripped while a scope was open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tripped {
    /// The deadline passed.
    pub timed_out: bool,
    /// The cancel token was cancelled.
    pub cancelled: bool,
    /// An XML part nested deeper than the cap.
    pub too_deep: bool,
}

/// An open scope; dropping it restores the state that was there before (scopes nest).
pub(crate) struct Scope {
    prev: State,
    prev_cancel: Option<Arc<AtomicBool>>,
}

impl Scope {
    /// Opens a scope with `deadline`, `cancel` and `max_xml_depth` for this thread.
    pub(crate) fn enter(
        deadline: Option<Instant>,
        cancel: Option<Arc<AtomicBool>>,
        max_xml_depth: usize,
    ) -> Scope {
        Scope::open(deadline, cancel, Some(max_xml_depth))
    }

    /// Opens a scope that only stops: no depth cap, no fixed date ([`in_scope`] stays as it
    /// was).
    pub(crate) fn stoppable(deadline: Option<Instant>, cancel: Option<Arc<AtomicBool>>) -> Scope {
        Scope::open(deadline, cancel, max_xml_depth())
    }

    fn open(
        deadline: Option<Instant>,
        cancel: Option<Arc<AtomicBool>>,
        max_xml_depth: Option<usize>,
    ) -> Scope {
        let prev = STATE.with(|s| s.get());
        let has_cancel = cancel.is_some();
        let prev_cancel = CANCEL.with(|c| c.replace(cancel));
        STATE.with(|s| {
            s.set(State {
                deadline,
                max_xml_depth,
                timed_out: false,
                cancelled: false,
                too_deep: false,
                has_cancel,
            })
        });
        Scope { prev, prev_cancel }
    }

    /// What tripped so far in this scope (a cancel or a deadline that passed after the last
    /// poll counts too).
    pub(crate) fn tripped(&self) -> Tripped {
        Scope::now()
    }

    /// What tripped in the scope this thread is in.
    pub(crate) fn now() -> Tripped {
        expired();
        let s = STATE.with(|s| s.get());
        Tripped {
            timed_out: s.timed_out,
            cancelled: s.cancelled,
            too_deep: s.too_deep,
        }
    }
}

/// A scope without the current deadline and cancel token (the XML depth cap stays), for
/// work whose result is kept and so must not stop half way, inside a call that may stop
/// (a sheet's layout after its cells were read). Dropping it restores the outer scope as it
/// was.
pub(crate) fn unguarded() -> Scope {
    let prev = STATE.with(|s| s.get());
    let prev_cancel = CANCEL.with(|c| c.replace(None));
    STATE.with(|s| {
        s.set(State {
            deadline: None,
            max_xml_depth: prev.max_xml_depth,
            timed_out: false,
            cancelled: false,
            too_deep: false,
            has_cancel: false,
        })
    });
    Scope { prev, prev_cancel }
}

/// [`unguarded`] inside a scope of [`Scope::stoppable`], for the work after a sheet's cells are
/// read; `None` in a preview, which drops the workbook with its result, and outside a scope.
pub(crate) fn whole() -> Option<Scope> {
    (can_stop() && !in_scope()).then(unguarded)
}

impl Drop for Scope {
    fn drop(&mut self) {
        let prev_cancel = self.prev_cancel.take();
        CANCEL.with(|c| c.replace(prev_cancel));
        STATE.with(|s| s.set(self.prev));
    }
}

/// Whether the current scope must stop: its deadline passed or its cancel token was
/// cancelled (sticky once true). False outside a scope.
pub(crate) fn expired() -> bool {
    STATE.with(|s| {
        let mut st = s.get();
        if st.timed_out || st.cancelled {
            return true;
        }
        if st.has_cancel
            && CANCEL.with(|c| {
                c.borrow()
                    .as_ref()
                    .is_some_and(|f| f.load(Ordering::Relaxed))
            })
        {
            st.cancelled = true;
            s.set(st);
            return true;
        }
        match st.deadline {
            Some(d) if Instant::now() >= d => {
                st.timed_out = true;
                s.set(st);
                true
            }
            _ => false,
        }
    })
}

/// [`expired`] every `every`-th step of a loop (`step` counts from 0): the cheap form for
/// tight record and character loops.
pub(crate) fn expired_every(step: usize, every: usize) -> bool {
    step.is_multiple_of(every.max(1)) && expired()
}

/// Whether the current scope has a deadline or a cancel token.
pub(crate) fn can_stop() -> bool {
    STATE.with(|s| {
        let st = s.get();
        st.deadline.is_some() || st.has_cancel
    })
}

/// The XML depth cap of the current scope; `None` outside a preview.
pub(crate) fn max_xml_depth() -> Option<usize> {
    STATE.with(|s| s.get().max_xml_depth)
}

/// The current scope's deadline, cancel flag and depth cap, to open the same scope on a
/// worker thread ([`Scope::enter`]); `None` outside a scope.
pub(crate) fn current() -> Option<(Option<Instant>, Option<Arc<AtomicBool>>, usize)> {
    let st = STATE.with(|s| s.get());
    let depth = st.max_xml_depth?;
    let cancel = CANCEL.with(|c| c.borrow().clone());
    Some((st.deadline, cancel, depth))
}

/// The deadline and cancel flag of the current scope, to open the same one on a worker thread with
/// [`Scope::stoppable`].
pub(crate) fn stopping() -> (Option<Instant>, Option<Arc<AtomicBool>>) {
    let deadline = STATE.with(|s| s.get().deadline);
    (deadline, CANCEL.with(|c| c.borrow().clone()))
}

/// Whether a preview scope is open on this thread.
pub(crate) fn in_scope() -> bool {
    max_xml_depth().is_some()
}

/// Records that an XML part went over the depth cap.
pub(crate) fn note_too_deep() {
    STATE.with(|s| {
        let mut st = s.get();
        st.too_deep = true;
        s.set(st);
    });
}
