//! The text lines of a layout that is kept. Only the newest version of a document needs them; an
//! older one, kept as the base of an update, needs no more than to tell whether a page's lines
//! are the same.

use std::sync::{Arc, Mutex, MutexGuard};

use amba_office::docx_layout::{LineBytes, PageLines, PagedDocument, RecordedLines, TurnedText};
use amba_office_view::Page;

/// Pages of one layout whose text is kept to be read again. The links of a page are written from its
/// text and that of the pages beside it, and an edit has those of the pages around it written anew:
/// seven pages at most, when nothing but text stands on them.
pub(crate) const KEPT_TEXTS: usize = 8;

/// The lines of each page. They are built page by page, when a page is asked for.
#[derive(Default)]
pub(crate) struct KeptLines(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    /// They were recorded and not dropped since.
    here: bool,
    pages: Arc<Vec<RecordedLines>>,
    /// The text of the pages read last, the newest first, at most [`KEPT_TEXTS`].
    texts: Vec<(usize, Arc<Page>)>,
    /// The pages whose text was made, each time it was.
    #[cfg(test)]
    made: Vec<usize>,
}

impl KeptLines {
    /// Takes the lines out of `doc`, which was laid out with them when `recorded`.
    pub(crate) fn take(doc: &mut PagedDocument, recorded: bool) -> KeptLines {
        KeptLines(Mutex::new(Kept {
            here: recorded,
            pages: Arc::new(std::mem::take(&mut doc.lines)),
            ..Kept::default()
        }))
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Where the text stands on the pages. After [`forget`](Self::forget) the places are still there.
    pub(crate) fn places(&self) -> Arc<Vec<RecordedLines>> {
        self.pages()
    }

    /// The pages as they are now. The lock is held for this copy of a pointer only; lines are built
    /// and compared without it.
    fn pages(&self) -> Arc<Vec<RecordedLines>> {
        self.kept().pages.clone()
    }

    /// The pages, when their lines are here.
    fn recorded(&self) -> Option<Arc<Vec<RecordedLines>>> {
        let kept = self.kept();
        kept.here.then(|| kept.pages.clone())
    }

    /// Whether the lines are here: they were recorded and not dropped since.
    pub(crate) fn are_here(&self) -> bool {
        self.kept().here
    }

    /// The lines of page `i`.
    pub(crate) fn page(&self, i: usize) -> Option<LineBytes> {
        // Built outside the lock: a version dropped meanwhile stays until this page is read.
        self.recorded()?.get(i)?.encoded().cloned()
    }

    /// The letters of page `i` that are drawn from right to left, which its lines leave out.
    pub(crate) fn turned(&self, i: usize) -> Vec<TurnedText> {
        let pages = self.recorded();
        let page = pages.as_ref().and_then(|p| p.get(i));
        page.map_or_else(Vec::new, |p| p.turned().to_vec())
    }

    /// The text of page `i`: the one kept, or what `make` makes of its lines and of the letters they
    /// leave out. `None` when the lines were dropped.
    pub(crate) fn text(
        &self,
        i: usize,
        make: impl FnOnce(PageLines, &[TurnedText]) -> Page,
    ) -> Option<Arc<Page>> {
        let pages = {
            let mut kept = self.kept();
            if let Some(at) = kept.texts.iter().position(|(page, _)| *page == i) {
                let hit = kept.texts.remove(at);
                let text = hit.1.clone();
                kept.texts.insert(0, hit);
                return Some(text);
            }
            kept.here.then(|| kept.pages.clone())?
        };
        // Made outside the lock, as the lines are.
        let page = pages.get(i)?;
        let text = Arc::new(make(page.encoded()?.decode().ok()?, page.turned()));
        let mut kept = self.kept();
        #[cfg(test)]
        kept.made.push(i);
        // Dropped meanwhile: nothing is kept for an older version.
        if kept.here {
            kept.texts.retain(|(page, _)| *page != i);
            kept.texts.insert(0, (i, text.clone()));
            kept.texts.truncate(KEPT_TEXTS);
        }
        Some(text)
    }

    /// Drops the lines and the text they are made of. What they were made of stays known.
    pub(crate) fn forget(&self) {
        let mut kept = self.kept();
        if std::mem::take(&mut kept.here) {
            kept.texts = Vec::new();
            let pages = Arc::make_mut(&mut kept.pages);
            pages.iter_mut().for_each(RecordedLines::release);
        }
    }

    /// Whether page `i` has the same lines in both. No lines are built for it: a page whose
    /// paragraphs were laid out again counts as changed.
    pub(crate) fn same(&self, other: &KeptLines, i: usize) -> bool {
        // One lock at a time: both can be the same lines, and another thread can ask the other way
        // round.
        let a = self.pages();
        let b = other.pages();
        match (a.get(i), b.get(i)) {
            (Some(a), Some(b)) => a.same_source(b),
            (None, None) => true,
            _ => false,
        }
    }

    /// The pages whose lines were built.
    #[cfg(test)]
    pub(crate) fn built(&self) -> Vec<usize> {
        let pages = self.pages();
        let built = pages.iter().enumerate().filter(|(_, p)| p.is_encoded());
        built.map(|(i, _)| i).collect()
    }

    /// The pages whose text was made since the last call, in that order.
    #[cfg(test)]
    pub(crate) fn made(&self) -> Vec<usize> {
        std::mem::take(&mut self.kept().made)
    }

    /// How many pages have their text kept.
    #[cfg(test)]
    pub(crate) fn texts(&self) -> usize {
        self.kept().texts.len()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;

    /// An update between two layouts that are one (an unchanged file), and two updates at once
    /// that ask for the same two layouts the other way round.
    #[test]
    fn lines_are_compared_without_waiting_for_each_other() {
        let lines = || {
            KeptLines(Mutex::new(Kept {
                here: true,
                pages: Arc::new(vec![RecordedLines::default()]),
                ..Kept::default()
            }))
        };
        let (a, b) = (Arc::new(lines()), Arc::new(lines()));
        let (done, wait) = channel();
        for (a, b) in [(a.clone(), a.clone()), (a.clone(), b.clone()), (b, a)] {
            let done = done.clone();
            std::thread::spawn(move || {
                let same = (0..20_000).all(|_| a.same(&b, 0));
                done.send(same).unwrap();
            });
        }
        for _ in 0..3 {
            // A thread that waits for ever is a failure here, not a test run that never ends.
            assert_eq!(wait.recv_timeout(Duration::from_secs(60)), Ok(true));
        }
    }
}
