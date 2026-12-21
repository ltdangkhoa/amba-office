//! How much of a worksheet the grid reads: the head first, the whole sheet later.
//!
//! The first grid call on a sheet reads its first rows only ([`HEAD_ROWS`] past the rows
//! asked, at least [`Limits::max_thumb_cells`] cells) and keeps that head in the document,
//! so the first tile and a partial layout come before the rest of the part is even inflated.
//! A tile past the head re-reads a longer head (twice the rows, or more), which costs less
//! than the whole sheet as long as the head stays under half of it; past that point, or for
//! [`Document::sheet_find`] and [`Document::sheet_complete`], the whole sheet is read and
//! kept by the workbook, and the head is dropped. [`SheetLoader`] does that full read away
//! from the document, so a host can run it on a worker thread while tiles keep coming from
//! the head.

use std::sync::Arc;

use super::render::{self, package_error, Book, Laid};
use super::{forget_partial, guard, guarded, kind, Document, Error, Kind, Limits};
use crate::xlsx::view::{SheetLayout, SheetTail, ViewSheet, ViewWorkbook};

/// Rows read past the last row a call asks for when a head is read or grown: a few
/// milliseconds of parsing, so scrolling the first screens does not read again.
pub(super) const HEAD_ROWS: u32 = 2_048;

/// The head of the sheet a grid looks at: tab index, the rows read and how many.
pub(super) struct Head {
    tab: usize,
    sheet: Arc<ViewSheet>,
    rows: u32,
    /// Read with the tail of a whole read ([`SheetTail`]).
    grafted: bool,
}

/// How much of a sheet a call needs.
#[derive(Clone, Copy)]
pub(super) enum Need {
    /// Whatever is read already, else a head.
    Any,
    /// Rows up to this one (exclusive).
    Rows(u32),
    /// The whole sheet.
    Whole,
}

/// What a call was served from: the whole sheet, or a head of this many rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Read {
    Whole,
    Head(u32),
}

impl Document {
    /// Runs `f` on visible worksheet `sheet`, read as far as `need` asks, inside the call's
    /// guard; `f` gets the book, the sheet, how it was read and a getter of the style table
    /// in [`Document::locale`]. A stopped call drops the workbook, never the head.
    pub(super) fn with_sheet<T>(
        &mut self,
        sheet: usize,
        need: Need,
        f: impl FnOnce(
            &Book,
            &Arc<ViewSheet>,
            Read,
            &dyn Fn() -> Result<Arc<crate::xlsx::style_table::StyleTable>, Error>,
        ) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if kind(self.format) != Kind::Sheet {
            return Err(Error::Unsupported(self.format));
        }
        let (limits, locale) = (self.limits.clone(), self.locale);
        let Document {
            package,
            laid,
            head,
            grid,
            ..
        } = self;
        let tail = grid.layout(sheet).and_then(|l| l.tail.clone());
        let out = guarded(&limits, || {
            let book = render::book(laid, package, &limits, false)?;
            let index = tab_of(book, sheet)?;
            // A whole read the document kept serves any need; a new one is kept.
            let (view, read) = match grid.sheet(index) {
                Some(kept) => {
                    if head.as_ref().is_some_and(|h| h.tab == index) {
                        *head = None;
                    }
                    (kept, Read::Whole)
                }
                None => {
                    let (view, read) =
                        sheet_view(book, index, head, need, tail.as_deref(), &limits)?;
                    if read == Read::Whole {
                        grid.keep_sheet(index, view.clone());
                    }
                    (view, read)
                }
            };
            if guard::expired() {
                return Err(Error::Timeout);
            }
            let table = || book.style_table(locale).map_err(package_error);
            f(book, &view, read, &table)
        });
        forget_partial(laid, &out);
        out
    }

    /// Reads visible worksheet `sheet` in full and keeps it: later tiles come from the whole
    /// sheet (merges, conditional formats, hyperlinks and computed formulas included) and
    /// its layout is exact. Returns that layout. A host calls it after the first tiles are
    /// painted, then repaints with the returned layout; [`Document::sheet_loader`] does the
    /// same read off the document, for a worker thread.
    ///
    /// Honours the limits, the deadline and the [`super::Cancel`] token; a call they stop
    /// leaves the head read so far in place, so tiles keep coming from it.
    pub fn sheet_complete(&mut self, sheet: usize) -> Result<SheetLayout, Error> {
        Ok(self.whole_layout(sheet)?.grid.layout.clone())
    }

    /// A full read of visible worksheet `sheet` that runs without the document: call
    /// [`SheetLoader::load`] on any thread (the document keeps serving tiles from the head
    /// meanwhile), then hand the result to [`Document::finish_sheet`]. Cheap: opens the
    /// workbook if needed and checks `sheet`. The loader takes the document's limits as they
    /// are now (deadline and cancel token included).
    pub fn sheet_loader(&mut self, sheet: usize) -> Result<SheetLoader, Error> {
        if kind(self.format) != Kind::Sheet {
            return Err(Error::Unsupported(self.format));
        }
        let limits = self.limits.clone();
        let Document { package, laid, .. } = self;
        let out = guarded(&limits, || {
            let book = render::book(laid, package, &limits, false)?;
            tab_of(book, sheet)
        });
        forget_partial(laid, &out);
        Ok(SheetLoader {
            package: self.package.clone(),
            limits,
            sheet,
            tab: out?,
        })
    }

    /// Takes the workbook a [`SheetLoader`] read for this document: tiles of its sheet now
    /// come from the whole sheet, and its exact layout is returned (as
    /// [`Document::sheet_complete`] does). [`Error::OutOfRange`] for a load of another
    /// document (a different package).
    pub fn finish_sheet(&mut self, loaded: LoadedSheet) -> Result<SheetLayout, Error> {
        if !Arc::ptr_eq(&loaded.package, &self.package) {
            return Err(Error::OutOfRange);
        }
        if self.head.as_ref().is_some_and(|h| h.tab == loaded.tab) {
            self.head = None;
        }
        let kept =
            super::grid::kept_layout(&loaded.book, &loaded.sheet, Read::Whole, loaded.sheet_index)?;
        let layout = kept.grid.layout.clone();
        self.grid.keep_sheet(loaded.tab, loaded.sheet);
        self.grid.keep_layout(loaded.sheet_index, kept);
        self.laid = Laid::Book(loaded.book, false);
        Ok(layout)
    }
}

#[cfg(test)]
impl Document {
    /// The tab and rows of the head the document keeps, if any (tests).
    pub(super) fn head_read(&self) -> Option<(usize, u32)> {
        self.head.as_ref().map(|h| (h.tab, h.rows))
    }
}

/// A full read of one worksheet, made by [`Document::sheet_loader`]; `Send`, so a host can
/// move it to a worker thread.
#[derive(Debug)]
pub struct SheetLoader {
    package: Arc<[u8]>,
    limits: Limits,
    sheet: usize,
    tab: usize,
}

impl SheetLoader {
    /// The visible sheet this loader reads (the index given to [`Document::sheet_loader`]).
    pub fn sheet(&self) -> usize {
        self.sheet
    }

    /// Opens the workbook and reads the sheet in full: the slow part (seconds on a sheet of
    /// millions of rows). Honours the loader's limits, deadline and cancel token; a stopped
    /// load returns the error and nothing is kept.
    pub fn load(self) -> Result<LoadedSheet, Error> {
        let limits = self.limits;
        let package = self.package;
        let (tab, sheet_index) = (self.tab, self.sheet);
        guarded(&limits, || {
            let wb = ViewWorkbook::from_shared_with_limits(package.clone(), &limits.zip)
                .map_err(package_error)?;
            let sheet = wb.sheet_at(tab).map_err(package_error)?;
            if guard::expired() {
                return Err(Error::Timeout);
            }
            Ok(LoadedSheet {
                package: package.clone(),
                book: Box::new(Book::new(wb)),
                sheet,
                sheet_index,
                tab,
            })
        })
    }
}

/// A workbook with one sheet read in full ([`SheetLoader::load`]), for
/// [`Document::finish_sheet`].
pub struct LoadedSheet {
    package: Arc<[u8]>,
    book: Box<Book>,
    sheet: Arc<ViewSheet>,
    sheet_index: usize,
    tab: usize,
}

impl std::fmt::Debug for LoadedSheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadedSheet")
            .field("tab", &self.tab)
            .finish()
    }
}

/// The tab index of visible worksheet `sheet`.
pub(super) fn tab_of(book: &Book, sheet: usize) -> Result<usize, Error> {
    render::visible_sheets(book)
        .into_iter()
        .nth(sheet)
        .map(|(i, _)| i)
        .ok_or(Error::OutOfRange)
}

/// The rows of the next head after `have` rows when a call asks up to `end`.
fn head_rows(end: u32, have: u32) -> u32 {
    end.saturating_add(HEAD_ROWS).max(have.saturating_mul(2))
}

/// The sheet at tab `index` read as far as `need` asks: the workbook's kept sheet when it
/// has one, the head when it covers the call, else a longer head or the whole sheet.
fn sheet_view(
    book: &Book,
    index: usize,
    head: &mut Option<Head>,
    need: Need,
    tail: Option<&SheetTail>,
    limits: &Limits,
) -> Result<(Arc<ViewSheet>, Read), Error> {
    let drop_head = |head: &mut Option<Head>| {
        if head.as_ref().is_some_and(|h| h.tab == index) {
            *head = None;
        }
    };
    if let Some(kept) = book.kept_sheet(index) {
        drop_head(head);
        return Ok((kept.map_err(package_error)?, Read::Whole));
    }
    // A head read before the tail was kept paints less than the whole sheet: read again.
    let have = head
        .as_ref()
        .filter(|h| h.tab == index && (h.grafted || tail.is_none()));
    let rows = match (need, have) {
        (Need::Whole, _) => None,
        (Need::Any, Some(h)) => return Ok((h.sheet.clone(), Read::Head(h.rows))),
        (Need::Rows(end), Some(h)) if h.rows >= end => {
            return Ok((h.sheet.clone(), Read::Head(h.rows)))
        }
        (Need::Rows(end), Some(h)) => {
            let rows = head_rows(end, h.rows);
            // Past half of the rows the sheet declares, the whole read costs less than
            // reading a head this long now and the rest later.
            let declared = h.sheet.dimension().map(|d| d.last_row.saturating_add(1));
            match declared {
                Some(d) if u64::from(rows) * 2 >= u64::from(d) => None,
                _ => Some(rows),
            }
        }
        (Need::Any, None) => Some(head_rows(0, 0)),
        (Need::Rows(end), None) => Some(head_rows(end, 0)),
    };
    let Some(rows) = rows else {
        let whole = book.sheet_at(index).map_err(package_error)?;
        drop_head(head);
        return Ok((whole, Read::Whole));
    };
    let read = book
        .sheet_head_tail(index, rows, limits.max_thumb_cells.max(1), tail)
        .map_err(package_error)?;
    match read.rows_read {
        Some(rows) => {
            *head = Some(Head {
                tab: index,
                sheet: read.sheet.clone(),
                rows,
                grafted: tail.is_some(),
            });
            Ok((read.sheet, Read::Head(rows)))
        }
        None => {
            drop_head(head);
            Ok((read.sheet, Read::Whole))
        }
    }
}
