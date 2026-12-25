use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use amba_office::activity::TargetSet;

use crate::{Actor, Hash, RevisionId, SessionError, SheetInfo, Version};

/// Something that happened to a file of the session.
///
/// `seq` counts a file's writes and is given out under the file's lock, so its order is the
/// order of the writes. Match with `..`: events may gain fields.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum SessionEvent {
    /// The file was opened for viewing.
    #[non_exhaustive]
    Opened {
        /// The file.
        path: PathBuf,
        /// Its version.
        version: Version,
    },
    /// The file's views were dropped.
    #[non_exhaustive]
    Closed {
        /// The file.
        path: PathBuf,
    },
    /// A write is about to be worked out. [`Written`](SessionEvent::Written) or
    /// [`Dropped`](SessionEvent::Dropped) with the same `seq` follows.
    #[non_exhaustive]
    Intent {
        /// The file.
        path: PathBuf,
        /// The write.
        seq: u64,
        /// Who writes.
        actor: Actor,
        /// Where the change will land, as far as known.
        places: TargetSet,
        /// The file will be replaced as a whole, so `places` says nothing useful.
        whole_file: bool,
    },
    /// The file was written.
    #[non_exhaustive]
    Written {
        /// The file.
        path: PathBuf,
        /// The write.
        seq: u64,
        /// Who wrote.
        actor: Actor,
        /// The file's version after the write; `None` when it could not be read.
        version: Option<Version>,
        /// The hash of the bytes written.
        after_hash: Hash,
        /// The revision that keeps the bytes from before, if one was recorded.
        revision: Option<RevisionId>,
        /// Where the change landed.
        places: TargetSet,
        /// The file was replaced as a whole, so `places` says nothing useful.
        whole_file: bool,
    },
    /// An announced write did not happen. The file is unchanged.
    #[non_exhaustive]
    Dropped {
        /// The file.
        path: PathBuf,
        /// The write.
        seq: u64,
        /// Who tried.
        actor: Actor,
    },
    /// The rest of a large sheet is read, or could not be, after its first rows were shown. Or more
    /// cells of a sheet are marked as perhaps out of date now, in the same version: ask for the
    /// cells again.
    #[non_exhaustive]
    SheetReady {
        /// The file.
        path: PathBuf,
        /// The version that was read.
        version: Version,
        /// The sheet's place in the workbook, from 0.
        sheet: u32,
        /// The geometry of the whole sheet, or why it could not be read.
        layout: Result<Box<SheetInfo>, SessionError>,
    },
    /// A text document was read and laid out, for its viewer or ahead of it. A layout that was
    /// kept is reused without this event.
    #[non_exhaustive]
    DocumentLaidOut {
        /// The file.
        path: PathBuf,
        /// The version that was read.
        version: Version,
        /// Only the first pages were asked for.
        first_pages: bool,
        /// How long the layout took, without reading the file.
        took: Duration,
        /// The size of the document that was laid out, bytes.
        bytes: usize,
    },
    /// A slide deck was read and drawn. A drawing that was kept is reused without this event.
    #[non_exhaustive]
    DeckDrawn {
        /// The file.
        path: PathBuf,
        /// The version that was read.
        version: Version,
        /// How long the drawing took, without reading the file.
        took: Duration,
        /// How long the digests of the slides took after it.
        digested: Duration,
        /// The size of the deck that was drawn, bytes.
        bytes: usize,
        /// What was drawn as a stand-in, with counts, as
        /// [`SlideDeck::fallbacks`](amba_office::pptx_layout::SlideDeck::fallbacks) has it.
        fallbacks: BTreeMap<String, u32>,
    },
}

/// Hears what happens to files.
pub trait EventSink: Send + Sync {
    /// Called for each event, for writes while the file's lock is held. Hand the event on and
    /// return: a sink must not block or call the session.
    fn emit(&self, event: SessionEvent);
}
