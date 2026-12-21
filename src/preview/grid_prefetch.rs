//! Reading every visible sheet's grid layout away from the document, so that each later tab
//! switch is a cache hit: [`Document::prefetch_layouts`] → [`LayoutPrefetch::run`] on a worker
//! thread → [`Document::finish_prefetch`], the same shape as [`super::SheetLoader`]; or sheet
//! by sheet, [`LayoutPrefetch::run_next`] → [`Document::finish_prefetched_sheet`], so the
//! document lock is taken for one sheet at a time and a clicked sheet can go first
//! ([`LayoutPrefetch::prioritize`]).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use super::drawings::{drawings_of, KeptDrawings};
use super::grid::{fonts_of_sheet, kept_layout};
use super::grid_cache::KeptLayout;
use super::grid_read::Read;
use super::render::{self, package_error};
use super::{forget_partial, guard, guarded, kind, Document, Error, FontUse, Kind, Limits};
use crate::numfmt::Locale;
use crate::text::FontLibrary;
use crate::xlsx::style_table::StyleTable;
use crate::xlsx::view::{ViewSheet, ViewWorkbook};

/// The sheets a prefetch still has to read, and the one it is reading.
#[derive(Debug, Default)]
struct Queue {
    /// Visible sheet index and tab index, in reading order.
    pending: VecDeque<(usize, usize)>,
    in_flight: Option<usize>,
}

/// What [`LayoutPrefetch::prioritize`] found.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prioritized {
    /// The sheet is the next one [`LayoutPrefetch::run_next`] reads.
    Next,
    /// [`LayoutPrefetch::run_next`] is reading the sheet now: wait for that step and finish
    /// it rather than read the sheet again under the document.
    InFlight,
    /// The prefetch does not read the sheet (read already, or never queued): ask the
    /// document.
    NotQueued,
}

/// A handle on a [`LayoutPrefetch`]'s queue for another thread (the UI's), while the worker
/// owns the prefetch: [`PrefetchQueue::prioritize`] and [`PrefetchQueue::in_flight`].
#[derive(Clone, Debug)]
pub struct PrefetchQueue(Arc<Mutex<Queue>>);

impl PrefetchQueue {
    fn lock(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Moves visible sheet `sheet` to the front of the sheets still to read (see
    /// [`Prioritized`]).
    pub fn prioritize(&self, sheet: usize) -> Prioritized {
        let mut q = self.lock();
        if q.in_flight == Some(sheet) {
            return Prioritized::InFlight;
        }
        match q.pending.iter().position(|&(s, _)| s == sheet) {
            Some(i) => {
                if let Some(item) = q.pending.remove(i) {
                    q.pending.push_front(item);
                }
                Prioritized::Next
            }
            None => Prioritized::NotQueued,
        }
    }

    /// The visible sheet [`LayoutPrefetch::run_next`] is reading now, if any.
    pub fn in_flight(&self) -> Option<usize> {
        self.lock().in_flight
    }

    /// The visible sheets still to read, in reading order (the one in flight left out).
    pub fn pending(&self) -> Vec<usize> {
        self.lock().pending.iter().map(|s| s.0).collect()
    }
}

/// A read of the grid layouts of a workbook's visible sheets that runs without the document,
/// made by [`Document::prefetch_layouts`]; `Send`, so a host can move it to a worker thread.
pub struct LayoutPrefetch {
    package: Arc<[u8]>,
    limits: Limits,
    fonts: Arc<FontLibrary>,
    /// The document's locale when the prefetch was made: drawings are drawn in it.
    locale: Locale,
    queue: PrefetchQueue,
    /// Opened by the first step.
    book: Option<(ViewWorkbook, Arc<StyleTable>)>,
}

impl std::fmt::Debug for LayoutPrefetch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LayoutPrefetch")
            .field("sheets", &self.sheets())
            .field("in_flight", &self.queue.in_flight())
            .finish()
    }
}

/// Sheets read in full by [`LayoutPrefetch::run`], with their layouts and fonts, for
/// [`Document::finish_prefetch`].
pub struct PrefetchedLayouts {
    package: Arc<[u8]>,
    sheets: Vec<PrefetchedSheet>,
}

/// One sheet read in full by [`LayoutPrefetch::run_next`]: its exact layout, fonts and
/// drawings, for [`Document::finish_prefetched_sheet`].
pub struct PrefetchedSheet {
    package: Arc<[u8]>,
    sheet: usize,
    tab: usize,
    view: Arc<ViewSheet>,
    layout: KeptLayout,
    fonts: Vec<FontUse>,
    /// `None` when the sheet's drawing part cannot be read: the document reads it again
    /// when asked, and reports why.
    drawings: Option<KeptDrawings>,
}

impl PrefetchedSheet {
    /// The visible sheet read.
    pub fn sheet(&self) -> usize {
        self.sheet
    }
}

/// What [`Document::finish_prefetched_sheet_kept`] took from one prefetched sheet.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FinishedSheet {
    /// The visible sheet.
    pub sheet: usize,
    /// The sheet's layout was taken (false: the document had it already); what
    /// [`Document::finish_prefetched_sheet`] returns.
    pub layout_taken: bool,
    /// The whole sheet is kept in the document's cell budget, so its tiles come from it. When
    /// false (the sheet does not fit beside the sheet in use), a tile reads only the sheet's
    /// first rows down to the tile, never the whole sheet.
    pub kept: bool,
}

impl std::fmt::Debug for PrefetchedSheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrefetchedSheet")
            .field("sheet", &self.sheet)
            .finish()
    }
}

impl std::fmt::Debug for PrefetchedLayouts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrefetchedLayouts")
            .field("sheets", &self.sheets())
            .finish()
    }
}

impl PrefetchedLayouts {
    /// The visible sheets read, in reading order.
    pub fn sheets(&self) -> Vec<usize> {
        self.sheets.iter().map(|s| s.sheet).collect()
    }
}

impl LayoutPrefetch {
    /// The visible sheets this prefetch still reads, in reading order: at first those whose
    /// layout the document did not keep yet when [`Document::prefetch_layouts`] made it, in
    /// tab order.
    pub fn sheets(&self) -> Vec<usize> {
        self.queue.pending()
    }

    /// A handle on the queue for another thread: [`PrefetchQueue::prioritize`] while a
    /// worker owns this prefetch.
    pub fn queue(&self) -> PrefetchQueue {
        self.queue.clone()
    }

    /// Moves visible sheet `sheet` to the front of the sheets still to read
    /// ([`PrefetchQueue::prioritize`]).
    pub fn prioritize(&self, sheet: usize) -> Prioritized {
        self.queue.prioritize(sheet)
    }

    /// Reads the next sheet in full, with its exact layout, fonts and drawings: one step of
    /// [`LayoutPrefetch::run`], to finish with [`Document::finish_prefetched_sheet`]. The
    /// first step opens the workbook. `None` once every sheet is read.
    ///
    /// Honours the prefetch's limits, deadline and cancel token. A step they stop returns
    /// the error and puts its sheet back at the front, so a later step (with a prefetch made
    /// anew, since the token stays cancelled) reads it; a sheet that cannot be read
    /// (`Corrupt`, a limit) returns its error and is dropped from the queue.
    pub fn run_next(&mut self) -> Option<Result<PrefetchedSheet, Error>> {
        let (sheet, tab) = {
            let mut q = self.queue.lock();
            let next = q.pending.pop_front()?;
            q.in_flight = Some(next.0);
            next
        };
        let LayoutPrefetch {
            package,
            limits,
            fonts,
            locale,
            book,
            ..
        } = self;
        let out = guarded(limits, || {
            if book.is_none() {
                let wb = ViewWorkbook::from_shared_with_limits(package.clone(), &limits.zip)
                    .map_err(package_error)?;
                // Font names and styles do not depend on the locale.
                let table = wb.style_table(Locale::default()).map_err(package_error)?;
                *book = Some((wb, table));
            }
            let Some((wb, table)) = book.as_ref() else {
                return Err(Error::Corrupt("no workbook".into()));
            };
            if guard::expired() {
                return Err(Error::Timeout);
            }
            let view = wb.sheet_at(tab).map_err(package_error)?;
            if guard::expired() {
                return Err(Error::Timeout);
            }
            let layout = kept_layout(wb, &view, Read::Whole, sheet)?;
            let fonts_used = fonts_of_sheet(&view, table, fonts, true)?;
            let drawings = match drawings_of(wb, tab, sheet, &layout.grid.layout, fonts, *locale) {
                Ok(d) => Some(d),
                Err(e @ (Error::Timeout | Error::Cancelled)) => return Err(e),
                Err(_) => None,
            };
            Ok(PrefetchedSheet {
                package: package.clone(),
                sheet,
                tab,
                view,
                layout,
                fonts: fonts_used,
                drawings,
            })
        });
        let mut q = self.queue.lock();
        q.in_flight = None;
        if matches!(
            out,
            Err(Error::Timeout | Error::Cancelled | Error::TooLarge(super::Limit::XmlDepth))
        ) {
            q.pending.push_front((sheet, tab));
        }
        Some(out)
    }

    /// Opens the workbook and reads each sheet in full, in reading order, with its exact
    /// layout, fonts and drawings: the slow part, every [`LayoutPrefetch::run_next`] step in
    /// one call. Honours the prefetch's limits, deadline and cancel token, checked between
    /// sheets and inside each read; a stopped run returns the error and nothing is kept.
    pub fn run(mut self) -> Result<PrefetchedLayouts, Error> {
        let mut sheets = Vec::new();
        while let Some(step) = self.run_next() {
            sheets.push(step?);
        }
        Ok(PrefetchedLayouts {
            package: self.package,
            sheets,
        })
    }
}

impl Document {
    /// A read of the grid layouts of every visible sheet whose layout is not kept yet, to run
    /// off the document: call [`LayoutPrefetch::run`] on any thread (the document keeps
    /// serving meanwhile), then hand the result to [`Document::finish_prefetch`]; or step by
    /// step, [`LayoutPrefetch::run_next`] then [`Document::finish_prefetched_sheet`] per
    /// sheet. Every later [`Document::sheet_layout_json`], [`Document::sheet_fonts`] and
    /// [`Document::sheet_drawings`] (in the locale the document has now) of those sheets is
    /// then a cache hit, and their tiles come from the whole sheets read. A host makes it
    /// after the first sheet is painted.
    ///
    /// Cheap: opens the workbook if needed and lists its sheets. The prefetch takes the
    /// document's limits as they are now (deadline and cancel token included).
    /// [`Error::Unsupported`] for a file that is not a workbook.
    pub fn prefetch_layouts(&mut self) -> Result<LayoutPrefetch, Error> {
        if kind(self.format) != Kind::Sheet {
            return Err(Error::Unsupported(self.format));
        }
        let limits = self.limits.clone();
        let Document {
            package,
            laid,
            grid,
            ..
        } = self;
        let out = guarded(&limits, || {
            let book = render::book(laid, package, &limits, false)?;
            Ok(render::visible_sheets(book)
                .into_iter()
                .enumerate()
                .map(|(sheet, (tab, _))| (sheet, tab))
                // Done: the layout is kept, and so are its fonts or the whole sheet they
                // come from (a host that skipped `sheet_fonts` after `finish_sheet`).
                .filter(|&(sheet, tab)| {
                    grid.layout(sheet).is_none()
                        || (grid.fonts(sheet).is_none() && !grid.has_sheet(tab))
                })
                .collect())
        });
        forget_partial(laid, &out);
        Ok(LayoutPrefetch {
            package: self.package.clone(),
            limits,
            fonts: self.fonts.clone(),
            locale: self.locale,
            queue: PrefetchQueue(Arc::new(Mutex::new(Queue {
                pending: out?,
                in_flight: None,
            }))),
            book: None,
        })
    }

    /// Keeps what a [`LayoutPrefetch`] read for this document: each sheet's exact layout and
    /// JSON, its fonts, its drawings, and the whole sheet while the document's cell budget
    /// allows (a sheet in use is never dropped for a prefetched one). A sheet the document
    /// read meanwhile keeps its own entries ([`Document::finish_prefetched_sheet`]). Returns
    /// how many sheets it took. [`Error::OutOfRange`] for a prefetch of another document (a
    /// different package).
    pub fn finish_prefetch(&mut self, done: PrefetchedLayouts) -> Result<usize, Error> {
        if !Arc::ptr_eq(&done.package, &self.package) {
            return Err(Error::OutOfRange);
        }
        let mut n = 0;
        for p in done.sheets {
            n += usize::from(self.finish_prefetched_sheet(p)?);
        }
        Ok(n)
    }

    /// Keeps one sheet a [`LayoutPrefetch::run_next`] step read: what
    /// [`Document::finish_prefetch`] does for each sheet. Cheap (no read), so a host takes the
    /// document lock for this only. Entries the document already has (a sheet read while
    /// the step ran) are kept as they are, and the drawings only when the document's locale
    /// is still the prefetch's. Returns whether the sheet's layout was taken (false: the
    /// document had it); [`Document::finish_prefetched_sheet_kept`] also says whether the
    /// whole sheet was kept. [`Error::OutOfRange`] for a step of another document.
    pub fn finish_prefetched_sheet(&mut self, p: PrefetchedSheet) -> Result<bool, Error> {
        Ok(self.finish_prefetched_sheet_kept(p)?.layout_taken)
    }

    /// [`Document::finish_prefetched_sheet`], reporting what it took ([`FinishedSheet`]):
    /// whether the layout was taken and whether the whole sheet is kept. A whole sheet is
    /// kept when it fits in the document's cell budget beside the sheet in use (least
    /// recently used other sheets are dropped for it); the sheet in use is never dropped.
    pub fn finish_prefetched_sheet_kept(
        &mut self,
        p: PrefetchedSheet,
    ) -> Result<FinishedSheet, Error> {
        if !Arc::ptr_eq(&p.package, &self.package) {
            return Err(Error::OutOfRange);
        }
        let sheet = p.sheet;
        let grid = &mut self.grid;
        let kept = grid.offer_sheet(p.tab, p.view);
        if grid.fonts(sheet).is_none() {
            grid.keep_fonts(sheet, p.fonts);
        }
        if let Some(d) = p.drawings {
            if d.locale == self.locale && grid.drawings(sheet, self.locale).is_none() {
                grid.keep_drawings(sheet, d);
            }
        }
        let layout_taken = grid.layout(sheet).is_none();
        if layout_taken {
            grid.keep_layout(sheet, p.layout);
        }
        Ok(FinishedSheet {
            sheet,
            layout_taken,
            kept,
        })
    }
}
