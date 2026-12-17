//! Reading every visible sheet's grid layout away from the document, so that each later tab
//! switch is a cache hit: [`Document::prefetch_layouts`] → [`LayoutPrefetch::run`] on a worker
//! thread → [`Document::finish_prefetch`], the same shape as [`super::SheetLoader`].

use std::sync::Arc;

use super::grid::{fonts_of_sheet, kept_layout};
use super::grid_cache::KeptLayout;
use super::grid_read::Read;
use super::render::{self, package_error};
use super::{forget_partial, guard, guarded, kind, Document, Error, FontUse, Kind, Limits};
use crate::numfmt::Locale;
use crate::text::FontLibrary;
use crate::xlsx::view::{ViewSheet, ViewWorkbook};

/// A read of the grid layouts of a workbook's visible sheets that runs without the document,
/// made by [`Document::prefetch_layouts`]; `Send`, so a host can move it to a worker thread.
#[derive(Debug)]
pub struct LayoutPrefetch {
    package: Arc<[u8]>,
    limits: Limits,
    fonts: Arc<FontLibrary>,
    /// Visible sheet index and tab index of each sheet to read.
    sheets: Vec<(usize, usize)>,
}

/// Sheets read in full by [`LayoutPrefetch::run`], with their layouts and fonts, for
/// [`Document::finish_prefetch`].
pub struct PrefetchedLayouts {
    package: Arc<[u8]>,
    sheets: Vec<Prefetched>,
}

struct Prefetched {
    sheet: usize,
    tab: usize,
    view: Arc<ViewSheet>,
    layout: KeptLayout,
    fonts: Vec<FontUse>,
}

impl std::fmt::Debug for PrefetchedLayouts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let sheets: Vec<usize> = self.sheets.iter().map(|s| s.sheet).collect();
        f.debug_struct("PrefetchedLayouts")
            .field("sheets", &sheets)
            .finish()
    }
}

impl PrefetchedLayouts {
    /// The visible sheets read, in tab order.
    pub fn sheets(&self) -> Vec<usize> {
        self.sheets.iter().map(|s| s.sheet).collect()
    }
}

impl LayoutPrefetch {
    /// The visible sheets this prefetch reads: those whose layout the document did not keep
    /// yet when [`Document::prefetch_layouts`] made it.
    pub fn sheets(&self) -> Vec<usize> {
        self.sheets.iter().map(|s| s.0).collect()
    }

    /// Opens the workbook and reads each sheet in full, in tab order, with its exact layout
    /// and fonts: the slow part. Honours the prefetch's limits, deadline and cancel token,
    /// checked between sheets and inside each read; a stopped run returns the error and
    /// nothing is kept.
    pub fn run(self) -> Result<PrefetchedLayouts, Error> {
        let LayoutPrefetch {
            package,
            limits,
            fonts,
            sheets,
        } = self;
        let read = guarded(&limits, || {
            let wb = ViewWorkbook::from_shared_with_limits(package.clone(), &limits.zip)
                .map_err(package_error)?;
            // Font names and styles do not depend on the locale.
            let table = wb.style_table(Locale::default()).map_err(package_error)?;
            let mut out = Vec::with_capacity(sheets.len());
            for (sheet, tab) in sheets {
                if guard::expired() {
                    return Err(Error::Timeout);
                }
                let view = wb.sheet_at(tab).map_err(package_error)?;
                if guard::expired() {
                    return Err(Error::Timeout);
                }
                let layout = kept_layout(&wb, &view, Read::Whole, sheet)?;
                let fonts = fonts_of_sheet(&view, &table, &fonts, true)?;
                out.push(Prefetched {
                    sheet,
                    tab,
                    view,
                    layout,
                    fonts,
                });
            }
            Ok(out)
        })?;
        Ok(PrefetchedLayouts {
            package,
            sheets: read,
        })
    }
}

impl Document {
    /// A read of the grid layouts of every visible sheet whose layout is not kept yet, to run
    /// off the document: call [`LayoutPrefetch::run`] on any thread (the document keeps
    /// serving meanwhile), then hand the result to [`Document::finish_prefetch`]. Every later
    /// [`Document::sheet_layout_json`] and [`Document::sheet_fonts`] of those sheets is then
    /// a cache hit, and their tiles come from the whole sheets read. A host makes it after the
    /// first sheet is painted.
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
                .filter(|(sheet, _)| grid.layout(*sheet).is_none() || grid.fonts(*sheet).is_none())
                .map(|(sheet, (tab, _))| (sheet, tab))
                .collect())
        });
        forget_partial(laid, &out);
        Ok(LayoutPrefetch {
            package: self.package.clone(),
            limits,
            fonts: self.fonts.clone(),
            sheets: out?,
        })
    }

    /// Keeps what a [`LayoutPrefetch`] read for this document: each sheet's exact layout and
    /// JSON, its fonts, and the whole sheet while the document's cell budget allows (a sheet
    /// in use is never dropped for a prefetched one). Returns how many sheets it took.
    /// [`Error::OutOfRange`] for a prefetch of another document (a different package).
    pub fn finish_prefetch(&mut self, done: PrefetchedLayouts) -> Result<usize, Error> {
        if !Arc::ptr_eq(&done.package, &self.package) {
            return Err(Error::OutOfRange);
        }
        let n = done.sheets.len();
        for p in done.sheets {
            self.grid.offer_sheet(p.tab, p.view);
            self.grid.keep_layout(p.sheet, p.layout);
            self.grid.keep_fonts(p.sheet, p.fonts);
        }
        Ok(n)
    }
}
