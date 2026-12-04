//! Parsed XML parts of the Word files in use, kept in memory by their exact bytes (WL5).
//!
//! Typing in a Word file opens the same package several times per write: the edit, then the
//! layout update (once for the table of contents, once for the pages). Each open used to parse
//! `word/document.xml` again. A part whose bytes match a kept entry byte for byte is handed a
//! copy of the tree parsed from those bytes instead, so a hit is the cold parse by
//! construction: nothing is keyed by path or file time, a changed file (an external writer, an
//! undo, a revert) simply has other bytes and parses again, and the disk stays the truth.
//!
//! Only trees parsed from bytes are kept, never a tree an edit built: serialising a tree and
//! parsing it back is not always the same tree (adjacent or empty text nodes), and a hit must
//! equal a cold read. The edit's changed part is parsed once by the next open and shared from
//! then on. The verifier keeps its own parser and never reads from here.

use std::sync::{Mutex, OnceLock};

use crate::verifier::xml::Doc;

/// Entries the shared cache keeps (a Word file has about ten XML parts).
pub const MAX_ENTRIES: usize = 48;
/// Raw bytes of all kept parts together; the trees take several times that.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;

struct Entry {
    raw: Vec<u8>,
    doc: Doc,
}

/// Parsed parts, most recently used first, bounded in entries and raw bytes.
pub struct HotParts {
    entries: Mutex<Vec<Entry>>,
    max_entries: usize,
    max_bytes: usize,
}

impl HotParts {
    /// An empty cache keeping at most `max_entries` parts and `max_bytes` raw bytes.
    pub fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: Mutex::new(Vec::new()),
            max_entries: max_entries.max(1),
            max_bytes,
        }
    }

    /// A copy of the tree parsed from exactly `raw`, when kept.
    pub fn get(&self, raw: &[u8]) -> Option<Doc> {
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        let i = entries.iter().position(|e| e.raw == raw)?;
        let hit = entries.remove(i);
        let doc = hit.doc.clone();
        entries.insert(0, hit);
        Some(doc)
    }

    /// Keeps `doc`, the tree just parsed from `raw`. A part larger than half the byte budget
    /// is not kept; older entries go to stay within both bounds.
    pub fn keep(&self, raw: &[u8], doc: &Doc) {
        if raw.len() > self.max_bytes / 2 {
            return;
        }
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        entries.retain(|e| e.raw != raw);
        entries.insert(
            0,
            Entry {
                raw: raw.to_vec(),
                doc: doc.clone(),
            },
        );
        let mut total = 0;
        let mut kept = 0;
        for e in entries.iter() {
            if kept == self.max_entries || total + e.raw.len() > self.max_bytes {
                break;
            }
            total += e.raw.len();
            kept += 1;
        }
        entries.truncate(kept);
    }

    /// Parts kept.
    pub fn len(&self) -> usize {
        self.entries.lock().map_or(0, |e| e.len())
    }

    /// Nothing kept.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Raw bytes of the kept parts.
    pub fn bytes(&self) -> usize {
        self.entries
            .lock()
            .map_or(0, |e| e.iter().map(|e| e.raw.len()).sum())
    }

    /// Whether the tree of exactly `raw` is kept (does not count as a use).
    pub fn contains(&self, raw: &[u8]) -> bool {
        self.entries
            .lock()
            .is_ok_and(|e| e.iter().any(|e| e.raw == raw))
    }
}

/// The cache shared by the Word edit engine and the Word layout.
pub fn shared() -> &'static HotParts {
    static SHARED: OnceLock<HotParts> = OnceLock::new();
    SHARED.get_or_init(|| HotParts::new(MAX_ENTRIES, MAX_BYTES))
}

#[cfg(test)]
#[path = "hot_parts_tests.rs"]
mod tests;
