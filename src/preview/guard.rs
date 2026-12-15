//! The preview's deadline and XML depth cap, seen by the readers and layout loops of the
//! calling thread while a preview call runs.
//!
//! A preview call enters a [`Scope`]; the XML parser, the Word flow, the slide loop and the
//! worksheet reader call [`expired`] between elements, paragraphs, slides and rows, and stop
//! early (as if truncated) once it is true. The preview then sees the trip and returns
//! `Error::Timeout`, never the partial result. Outside a scope (every non-preview caller)
//! nothing is set and the checks cost one thread-local read. No thread is created.

use std::cell::Cell;
use std::time::Instant;

#[derive(Clone, Copy, Default)]
struct State {
    deadline: Option<Instant>,
    max_xml_depth: Option<usize>,
    timed_out: bool,
    too_deep: bool,
}

thread_local! {
    static STATE: Cell<State> = const {
        Cell::new(State { deadline: None, max_xml_depth: None, timed_out: false, too_deep: false })
    };
}

/// What tripped while a scope was open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Tripped {
    /// The deadline passed.
    pub timed_out: bool,
    /// An XML part nested deeper than the cap.
    pub too_deep: bool,
}

/// An open scope; dropping it restores the state that was there before (scopes nest).
pub(crate) struct Scope {
    prev: State,
}

impl Scope {
    /// Opens a scope with `deadline` and `max_xml_depth` for this thread.
    pub(crate) fn enter(deadline: Option<Instant>, max_xml_depth: usize) -> Scope {
        let prev = STATE.with(|s| s.get());
        STATE.with(|s| {
            s.set(State {
                deadline,
                max_xml_depth: Some(max_xml_depth),
                timed_out: false,
                too_deep: false,
            })
        });
        Scope { prev }
    }

    /// What tripped so far in this scope.
    pub(crate) fn tripped(&self) -> Tripped {
        let s = STATE.with(|s| s.get());
        Tripped {
            timed_out: s.timed_out || s.deadline.is_some_and(|d| Instant::now() >= d),
            too_deep: s.too_deep,
        }
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        STATE.with(|s| s.set(self.prev));
    }
}

/// Whether the current scope's deadline has passed (sticky once true). False outside a scope.
pub(crate) fn expired() -> bool {
    STATE.with(|s| {
        let mut st = s.get();
        if st.timed_out {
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

/// The XML depth cap of the current scope; `None` outside a scope.
pub(crate) fn max_xml_depth() -> Option<usize> {
    STATE.with(|s| s.get().max_xml_depth)
}

/// Records that an XML part went over the depth cap.
pub(crate) fn note_too_deep() {
    STATE.with(|s| {
        let mut st = s.get();
        st.too_deep = true;
        s.set(st);
    });
}
