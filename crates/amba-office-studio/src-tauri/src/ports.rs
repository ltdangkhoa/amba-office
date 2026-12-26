//! What the studio gives the session: fonts, the revision store, the guard, the listener and the
//! clock.

use std::path::Path;
use std::sync::mpsc::Sender;
use std::sync::Arc;

use amba_office::clock::LocalTime;
use amba_office_session::{
    Actor, BusyGuard, BusyPhase, EventSink, Holder, Ports, RevisionStore, SessionEvent,
};

use chrono::{Datelike, Timelike};

use crate::fonts::ChartFonts;
use crate::watch::Watch;

/// One person and one app: nobody else holds a file. The session itself keeps two writes apart.
pub struct AlwaysFree;

impl BusyGuard for AlwaysFree {
    fn check(&self, _: &Path, _: &Actor, _: BusyPhase) -> Result<(), Holder> {
        Ok(())
    }
}

/// Hears the session. It is called with a file's lock held, so it only notes the studio's own
/// writes for the watcher and hands the rest to a thread.
pub struct Sink {
    pub watch: Arc<Watch>,
    pub to_page: Sender<SessionEvent>,
}

impl EventSink for Sink {
    fn emit(&self, event: SessionEvent) {
        match &event {
            SessionEvent::Intent { path, seq, .. } => self.watch.intent(path, *seq),
            SessionEvent::Dropped { path, seq, .. } => self.watch.dropped(path, *seq),
            SessionEvent::Written {
                path, seq, version, ..
            } => self.watch.written(path, *seq, version.clone()),
            SessionEvent::SheetReady { .. } => {
                // No receiver: the app is closing.
                let _ = self.to_page.send(event);
            }
            _ => {}
        }
    }
}

/// The date and time on the person's clock, for `TODAY()` and `NOW()`.
fn local_time() -> Option<LocalTime> {
    let now = chrono::Local::now();
    LocalTime::new(
        now.year(),
        now.month(),
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
    )
}

pub fn ports(store: Arc<dyn RevisionStore>, sink: Sink) -> Ports {
    let guard: Arc<dyn BusyGuard> = Arc::new(AlwaysFree);
    #[cfg(all(debug_assertions, feature = "qa"))]
    let (store, guard) = crate::qa::with_faults(store, guard);
    Ports::new(ChartFonts::default())
        .with_revisions(store)
        .with_busy(guard)
        .with_events(Arc::new(sink))
        .with_clock(local_time)
}
