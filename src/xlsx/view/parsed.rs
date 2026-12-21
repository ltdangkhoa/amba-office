//! The parsed sheets an open view keeps: at most [`MAX_PARSED_SHEETS`], the most recently
//! used. A sheet dropped from the cache is parsed again on its next use; callers still holding
//! its `Arc` keep their copy.

use std::sync::{Arc, Mutex, MutexGuard, TryLockError};

use super::ViewSheet;

/// How many parsed sheets a view keeps. Shared strings and styles are shared by all sheets
/// and stay for the view's lifetime.
pub const MAX_PARSED_SHEETS: usize = 3;

pub(super) type Slot = Mutex<Option<Arc<ViewSheet>>>;

pub(super) struct ParsedSheets {
    slots: Vec<Slot>,
    /// Indexes of the filled slots, least recently used first.
    recent: Mutex<Vec<usize>>,
}

impl ParsedSheets {
    pub(super) fn new(count: usize) -> Self {
        Self {
            slots: (0..count).map(|_| Mutex::new(None)).collect(),
            recent: Mutex::new(Vec::new()),
        }
    }

    /// A copy sharing every parsed sheet, in the same order of use.
    pub(super) fn snapshot(&self) -> Self {
        Self {
            slots: self
                .slots
                .iter()
                .map(|m| Mutex::new(lock(m).clone()))
                .collect(),
            recent: Mutex::new(lock(&self.recent).clone()),
        }
    }

    /// The slot of sheet `index`, locked. A caller that fills it calls [`Self::filled`] after
    /// releasing the lock.
    pub(super) fn slot(&self, index: usize) -> Option<MutexGuard<'_, Option<Arc<ViewSheet>>>> {
        self.slots.get(index).map(lock)
    }

    /// The parsed sheet `index`, if kept; marks it as just used.
    pub(super) fn get(&self, index: usize) -> Option<Arc<ViewSheet>> {
        let sheet = self.slots.get(index).and_then(|m| lock(m).clone())?;
        self.touch(index);
        Some(sheet)
    }

    /// The parsed sheet `index`, if kept, without marking it as used.
    pub(super) fn peek(&self, index: usize) -> Option<Arc<ViewSheet>> {
        self.slots.get(index).and_then(|m| lock(m).clone())
    }

    /// [`Self::get`] that does not wait: `None` also while the slot is locked (the sheet is
    /// being read by another caller).
    pub(super) fn try_get(&self, index: usize) -> Option<Arc<ViewSheet>> {
        let sheet = match self.slots.get(index)?.try_lock() {
            Ok(g) => g.clone(),
            Err(TryLockError::Poisoned(p)) => p.into_inner().clone(),
            Err(TryLockError::WouldBlock) => None,
        }?;
        self.touch(index);
        Some(sheet)
    }

    /// Records that slot `index` was filled or used, and empties the least recently used
    /// slots beyond the cap. No slot lock may be held by the caller.
    pub(super) fn filled(&self, index: usize) {
        let evict = {
            let mut recent = lock(&self.recent);
            recent.retain(|&i| i != index);
            recent.push(index);
            let over = recent.len().saturating_sub(MAX_PARSED_SHEETS);
            recent.drain(..over).collect::<Vec<_>>()
        };
        for i in evict {
            *lock(&self.slots[i]) = None;
        }
    }

    fn touch(&self, index: usize) {
        let mut recent = lock(&self.recent);
        if let Some(p) = recent.iter().position(|&i| i == index) {
            let i = recent.remove(p);
            recent.push(i);
        }
    }

    /// How many sheets are parsed and kept.
    pub(super) fn count(&self) -> usize {
        self.slots.iter().filter(|m| lock(m).is_some()).count()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}
