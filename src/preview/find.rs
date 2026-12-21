//! Find in one sheet or in every visible sheet, whole or a page at a time (epic X5, P3).
//!
//! [`Document::sheet_find`] keeps its result; [`Document::sheet_find_page`] returns the first
//! matches from a cell on and where the next page starts, so a host shows the first hits
//! before the rest of a large sheet is searched. [`Document::workbook_find`] and
//! [`Document::workbook_find_page`] do the same over the visible sheets in order. The search
//! itself is in `find_scan.rs`; the document keeps the workbook's lowercased shared strings,
//! the last string matches and the last page between calls. [`ViewFinder`] runs the same
//! search, with the same kept state, over a [`ViewWorkbook`] a host already holds open.
//! [`FindOptions::look_in`] matches formula cells on their formula text, and
//! [`FindOptions::for_replace`] on the stored input a replace would change.

use std::sync::{Arc, Weak};

use super::find_scan::{self, Hit, LowerStrings, Matcher, Search};
use super::grid_read::{tab_of, Need};
use super::render::{self, package_error};
use super::{forget_partial, guard, guarded, kind, Document, Error, FindOptions, Kind, Limits};
use crate::xlsx::replace::LookIn;
use crate::xlsx::style_table::StyleTable;
use crate::xlsx::view::{SharedStrings, ViewSheet, ViewWorkbook};

/// A page of [`Document::sheet_find_page`].
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FindPage {
    /// `(row, column)`, 0-based, row-major: at most the page's limit.
    pub cells: Vec<(u32, u32)>,
    /// The next match after the page: pass it as `from` for the next page. `None` when the
    /// page holds the last match.
    pub next: Option<(u32, u32)>,
}

/// The cells [`Document::workbook_find`] found.
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkbookMatches {
    /// `(sheet, row, column)`: `sheet` as in [`Document::sheet_find`], row and column 0-based;
    /// sheet by sheet, row-major; at most [`super::Limits::max_find_results`].
    pub cells: Vec<(usize, u32, u32)>,
    /// More cells matched than [`super::Limits::max_find_results`]; the rest are not listed.
    pub truncated: bool,
}

/// A page of [`Document::workbook_find_page`].
#[non_exhaustive]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorkbookFindPage {
    /// `(sheet, row, column)`, in [`WorkbookMatches::cells`] order: at most the page's limit.
    pub cells: Vec<(usize, u32, u32)>,
    /// The next match after the page: pass it as `from` for the next page. `None` when the
    /// page holds the last match of the workbook.
    pub next: Option<(usize, u32, u32)>,
}

/// The options and query a result answers.
#[derive(Clone, PartialEq, Eq)]
struct Asked {
    query: String,
    case_sensitive: bool,
    whole_cell: bool,
    look_in: LookIn,
    for_replace: bool,
}

impl Asked {
    fn new(query: &str, opts: FindOptions) -> Asked {
        Asked {
            query: query.to_string(),
            case_sensitive: opts.case_sensitive,
            whole_cell: opts.whole_cell,
            look_in: opts.look_in,
            for_replace: opts.for_replace,
        }
    }
}

/// What a document keeps between finds.
#[derive(Default)]
pub(super) struct FindMemo {
    /// The lowercased shared strings of the workbook.
    lower: Option<(Weak<SharedStrings>, Arc<LowerStrings>)>,
    /// The shared strings that matched the last query.
    strings: Option<(Weak<SharedStrings>, Asked, Arc<Vec<u64>>)>,
    /// The last page: the sheet, the question, the style table, where it started and its
    /// limit.
    last: Option<LastPage>,
}

struct LastPage {
    sheet: Weak<ViewSheet>,
    asked: Asked,
    /// The style table (one per workbook and locale) the shown texts came from.
    table: Weak<StyleTable>,
    from: Hit,
    limit: usize,
    hits: Vec<Hit>,
    next: Option<Hit>,
}

/// [`Error::InvalidOptions`] for options no find answers: [`LookIn::Both`] with
/// [`FindOptions::for_replace`] (a replace rewrites one text per cell).
fn check_options(opts: FindOptions) -> Result<(), Error> {
    if opts.for_replace && opts.look_in == LookIn::Both {
        return Err(Error::InvalidOptions(
            crate::xlsx::replace::BOTH_NOT_FOR_REPLACE.to_string(),
        ));
    }
    Ok(())
}

fn same<T>(weak: &Weak<T>, arc: &Arc<T>) -> bool {
    weak.upgrade().is_some_and(|w| Arc::ptr_eq(&w, arc))
}

impl FindMemo {
    /// A last page is kept (tests).
    #[cfg(test)]
    pub(super) fn has_last(&self) -> bool {
        self.last.is_some()
    }

    /// Bytes of the lowercased shared strings kept (tests).
    #[cfg(test)]
    pub(super) fn lower_bytes(&self) -> usize {
        self.lower.as_ref().map_or(0, |(_, l)| l.bytes())
    }

    /// One bit per shared string of `sst` that matches.
    fn strings(
        &mut self,
        sst: &Arc<SharedStrings>,
        asked: &Asked,
        m: &Matcher,
        threads: usize,
    ) -> Arc<Vec<u64>> {
        if let Some((t, a, bits)) = &self.strings {
            if same(t, sst) && a == asked {
                return bits.clone();
            }
        }
        // Replace folds per character: the kept Unicode lowercase does not apply.
        let lower = if asked.case_sensitive || asked.for_replace {
            None
        } else {
            match &self.lower {
                Some((t, l)) if same(t, sst) => Some(l.clone()),
                _ => {
                    let l = Arc::new(LowerStrings::of(sst, threads));
                    self.lower = Some((Arc::downgrade(sst), l.clone()));
                    Some(l)
                }
            }
        };
        let bits = Arc::new(find_scan::string_hits(sst, lower.as_deref(), m, threads));
        self.strings = Some((Arc::downgrade(sst), asked.clone(), bits.clone()));
        bits
    }

    /// The first `limit` matches in `view` from `from` on, and the next one.
    #[allow(clippy::too_many_arguments)]
    fn page(
        &mut self,
        view: &Arc<ViewSheet>,
        table: &Arc<StyleTable>,
        query: &str,
        opts: FindOptions,
        from: Hit,
        limit: usize,
    ) -> Result<(Vec<Hit>, Option<Hit>), Error> {
        check_options(opts)?;
        if query.is_empty() {
            return Ok((Vec::new(), None));
        }
        let asked = Asked::new(query, opts);
        if let Some(l) = &self.last {
            if same(&l.sheet, view)
                && l.asked == asked
                && same(&l.table, table)
                && l.from == from
                && l.limit == limit
            {
                return Ok((l.hits.clone(), l.next));
            }
        }
        let threads = if opts.threads == 0 || cfg!(target_arch = "wasm32") {
            find_scan::default_threads()
        } else {
            opts.threads.min(find_scan::MAX_THREADS)
        };
        let decimal = table.format_options().locale.data().decimal;
        let matcher = Matcher::new(query, opts, decimal);
        let sst = view.shared_strings();
        // Matching every string pays off when the sheet has about as many cells.
        let strings = (!sst.is_empty() && view.cell_count().saturating_mul(4) >= sst.len())
            .then(|| self.strings(sst, &asked, &matcher, threads));
        if guard::expired() {
            return Err(Error::Timeout);
        }
        let search = Search {
            view,
            table,
            matcher: &matcher,
            strings: strings.as_deref().map(Vec::as_slice),
            threads,
            look_in: opts.look_in,
            for_replace: opts.for_replace,
        };
        let (hits, next) = find_scan::search(&search, from, limit)?;
        self.last = Some(LastPage {
            sheet: Arc::downgrade(view),
            asked,
            table: Arc::downgrade(table),
            from,
            limit,
            hits: hits.clone(),
            next,
        });
        Ok((hits, next))
    }
}

impl Document {
    /// The first `limit` cells of visible worksheet `sheet` that match `query` (as
    /// [`Document::sheet_find`]: same shown text, same order), starting at cell `from`
    /// (row, column; `(0, 0)` for the first page), and the next match after them. A host
    /// shows the first page as soon as it comes, then asks for the next one from
    /// [`FindPage::next`]. Asking for the same page again answers from the document.
    ///
    /// Reads the whole sheet first (as [`Document::sheet_find`]); honours the deadline and the
    /// [`super::Cancel`] token while it searches. A limit of 0 returns no cells and the first
    /// match as `next`.
    pub fn sheet_find_page(
        &mut self,
        sheet: usize,
        query: &str,
        opts: FindOptions,
        from: (u32, u32),
        limit: usize,
    ) -> Result<FindPage, Error> {
        let mut memo = std::mem::take(&mut self.grid.find);
        let out = self.with_sheet(sheet, Need::Whole, |_, view, _, table| {
            let table = table()?;
            memo.page(view, &table, query, opts, from, limit)
        });
        self.grid.find = memo;
        let (cells, next) = out?;
        Ok(FindPage { cells, next })
    }

    /// The cells of every visible worksheet whose shown text matches `query`, sheet by sheet
    /// in [`Document::sheets`] order, each sheet as [`Document::sheet_find`] searches it. At
    /// most [`super::Limits::max_find_results`] cells, then
    /// [`WorkbookMatches::truncated`].
    ///
    /// A sheet the document keeps is searched as kept; another is read in full and kept only
    /// while it fits the document's cell budget beside the sheet in use (otherwise it is
    /// dropped after the search). [`Error::Unsupported`] for a file that is not a workbook.
    pub fn workbook_find(
        &mut self,
        query: &str,
        opts: FindOptions,
    ) -> Result<WorkbookMatches, Error> {
        let max = self.limits.max_find_results;
        let page = self.workbook_find_page(query, opts, (0, 0, 0), max)?;
        Ok(WorkbookMatches {
            cells: page.cells,
            truncated: page.next.is_some(),
        })
    }

    /// [`Document::workbook_find`] a page at a time: the first `limit` matches from cell
    /// `from` (sheet, row, column; `(0, 0, 0)` for the first page) on, and the next match
    /// after them. Sheets past the page are not read. A `from` past the last sheet gives an
    /// empty page.
    pub fn workbook_find_page(
        &mut self,
        query: &str,
        opts: FindOptions,
        from: (usize, u32, u32),
        limit: usize,
    ) -> Result<WorkbookFindPage, Error> {
        check_options(opts)?;
        let count = self.sheet_names()?.len();
        let mut page = WorkbookFindPage::default();
        if query.is_empty() {
            return Ok(page);
        }
        let mut left = limit;
        for sheet in from.0..count {
            let start = if sheet == from.0 {
                (from.1, from.2)
            } else {
                (0, 0)
            };
            let (hits, next) = self.find_in_sheet(sheet, query, opts, start, left)?;
            left -= hits.len();
            page.cells
                .extend(hits.into_iter().map(|(r, c)| (sheet, r, c)));
            if let Some((r, c)) = next {
                page.next = Some((sheet, r, c));
                break;
            }
        }
        Ok(page)
    }

    /// A page of visible sheet `sheet` for [`Document::workbook_find_page`]: the sheet kept,
    /// else read and offered to the cache without pushing out the sheet in use.
    fn find_in_sheet(
        &mut self,
        sheet: usize,
        query: &str,
        opts: FindOptions,
        from: Hit,
        limit: usize,
    ) -> Result<(Vec<Hit>, Option<Hit>), Error> {
        if kind(self.format) != Kind::Sheet {
            return Err(Error::Unsupported(self.format));
        }
        let (limits, locale) = (self.limits.clone(), self.locale);
        let mut memo = std::mem::take(&mut self.grid.find);
        let Document {
            package,
            laid,
            grid,
            ..
        } = self;
        let out = guarded(&limits, || {
            let book = render::book(laid, package, &limits, false)?;
            let tab = tab_of(book, sheet)?;
            let view = match grid.peek_sheet(tab) {
                Some(kept) => kept,
                None => {
                    let view = book.sheet_at(tab).map_err(package_error)?;
                    if guard::expired() {
                        return Err(Error::Timeout);
                    }
                    grid.offer_sheet(tab, view.clone());
                    view
                }
            };
            let table = book.style_table(locale).map_err(package_error)?;
            memo.page(&view, &table, query, opts, from, limit)
        });
        forget_partial(laid, &out);
        self.grid.find = memo;
        out
    }
}

/// Find over a workbook a host already holds open as a [`ViewWorkbook`] (for example the one
/// it edits through), with the same search as [`Document::sheet_find_page`] and
/// [`Document::workbook_find_page`]: the same matches, threads, pages, cancel and deadline,
/// without a second copy of the file in a [`Document`].
///
/// Keep one per workbook while the find bar is open: it keeps the workbook's lowercased
/// shared strings, the strings that matched the last query and the last page, keyed by the
/// sheet, shared strings and style table they came from (a sheet or workbook replaced after
/// an edit is a new one, so nothing stale is answered). Drop it (or call
/// [`ViewFinder::clear`]) when the bar closes.
#[derive(Default)]
pub struct ViewFinder {
    pub(super) memo: FindMemo,
}

impl ViewFinder {
    /// A finder that keeps nothing yet.
    pub fn new() -> ViewFinder {
        ViewFinder::default()
    }

    /// Forgets what the finder keeps (the lowercased strings, the last matches and page).
    pub fn clear(&mut self) {
        self.memo = FindMemo::default();
    }

    /// The first `limit` cells of `sheet` that match `query`, from cell `from` (row, column;
    /// `(0, 0)` for the first page) on, row-major, and the next match after them, as
    /// [`Document::sheet_find_page`] answers for the same sheet. `table` is the workbook's
    /// [`ViewWorkbook::style_table`] for the locale the texts are shown in. Runs of styled
    /// blank cells never match.
    ///
    /// Honours `limits`' deadline ([`Error::Timeout`]) and [`super::Cancel`] token
    /// ([`Error::Cancelled`]) within a block of cells; nothing else of `limits` applies.
    #[allow(clippy::too_many_arguments)]
    pub fn sheet_find_page(
        &mut self,
        sheet: &Arc<ViewSheet>,
        table: &Arc<StyleTable>,
        query: &str,
        opts: FindOptions,
        from: (u32, u32),
        limit: usize,
        limits: &Limits,
    ) -> Result<FindPage, Error> {
        let memo = &mut self.memo;
        let (cells, next) = guarded(limits, || memo.page(sheet, table, query, opts, from, limit))?;
        Ok(FindPage { cells, next })
    }

    /// The first `limit` matches over the sheets `tabs` (tab indexes of
    /// [`ViewWorkbook::sheets`], searched in that order) from `from` (tab, row, column) on, and
    /// the next match after them: pass it as `from` for the next page. A `from` whose tab is
    /// not in `tabs` starts at the first tab's first cell (`(tabs[0], 0, 0)` is the first
    /// page either way). Each sheet is searched as [`ViewFinder::sheet_find_page`] searches it;
    /// sheets past a full page are not read.
    ///
    /// Sheets are read into the workbook's own sheet cache, as [`ViewWorkbook::sheet_at`]
    /// reads them. The token and deadline are checked before each sheet, every 256 rows
    /// while a sheet not parsed yet is read (a stop there keeps nothing of it: the next read
    /// starts over), and while a sheet is searched. Once its cells are read, a sheet's layout
    /// and the values of formulas the file left uncached are made without a stop, so the
    /// sheet the workbook keeps is always whole.
    /// `0..book.sheets().len()` searches every tab, hidden ones included, in the order of
    /// [`crate::xlsx::replace::scan`] over the workbook.
    #[allow(clippy::too_many_arguments)]
    pub fn workbook_find_page(
        &mut self,
        book: &ViewWorkbook,
        table: &Arc<StyleTable>,
        tabs: &[usize],
        query: &str,
        opts: FindOptions,
        from: (usize, u32, u32),
        limit: usize,
        limits: &Limits,
    ) -> Result<WorkbookFindPage, Error> {
        check_options(opts)?;
        let mut page = WorkbookFindPage::default();
        if query.is_empty() {
            return Ok(page);
        }
        let (first, cell) = match tabs.iter().position(|&t| t == from.0) {
            Some(i) => (i, (from.1, from.2)),
            None => (0, (0, 0)),
        };
        let mut left = limit;
        for (i, &tab) in tabs.iter().enumerate().skip(first) {
            // The token and deadline are checked before the sheet and while its cells are
            // read: a stop there keeps nothing of the sheet.
            let view = guarded(limits, || {
                book.sheet_at_stoppable(tab).map_err(package_error)
            })?;
            let at = if i == first { cell } else { (0, 0) };
            let found = self.sheet_find_page(&view, table, query, opts, at, left, limits)?;
            left -= found.cells.len();
            page.cells
                .extend(found.cells.into_iter().map(|(r, c)| (tab, r, c)));
            if let Some((r, c)) = found.next {
                page.next = Some((tab, r, c));
                break;
            }
        }
        Ok(page)
    }
}
