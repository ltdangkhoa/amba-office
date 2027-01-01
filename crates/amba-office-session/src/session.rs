use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use amba_office::numfmt::Locale;
use amba_office::xlsx::view::{SpillRange, ValidationList, ViewWorkbook};

use crate::csv_view::CSV_SHEET_NAME;
use crate::deck_cache::{is_drawable, DeckCache};
use crate::document_cache::{is_layable, DocumentCache};
use crate::error::read_error;
use crate::find::Finds;
use crate::plan_validation::{self, CellRule};
use crate::reads::{Reading, Reads};
use crate::sheet::{self, Kind, PendingSheet};
use crate::view_cache::ViewCache;
use crate::{
    charts, FindAsk, FindMatches, Limits, Ports, SessionError, SessionEvent, SheetCharts,
    SheetInfo, SheetRef, Target, TileArea, Version,
};

/// Office files opened for viewing and editing. A clone is the same session.
///
/// Spreadsheets (`.xlsx`, `.xlsm`, `.xltx`, `.xltm`, `.xls`, `.xlsb`, `.ods`, `.csv`, `.tsv`) are
/// shown a sheet at a time: [`layout`](Session::layout) gives the sheet's geometry,
/// [`tile`](Session::tile) the cells of a window of it. Opened files are kept in memory, a few at
/// a time, and read again when they change on disk.
///
/// Text documents (`.docx`, `.docm`, `.dotx`, `.dotm`, `.doc`) are shown as pages:
/// [`document_layout`](Session::document_layout) says where everything stands,
/// [`document_page`](Session::document_page) gives a page to draw, and after an edit
/// [`document_update`](Session::document_update) gives the pages that changed.
///
/// Slide decks (`.pptx`, `.pptm`, `.potx`, `.potm`, `.ppt`) are drawn: [`deck_layout`](Session::deck_layout)
/// says what stands where, [`deck_slide`](Session::deck_slide) gives a slide to draw, and
/// [`deck_pdf`](Session::deck_pdf) a PDF.
///
/// Files are written by [`edit_cells`](Session::edit_cells), [`apply_ops`](Session::apply_ops),
/// [`plan_and_apply`](Session::plan_and_apply), [`create`](Session::create),
/// [`edit_document`](Session::edit_document),
/// [`write_document_from`](Session::write_document_from), the edits of
/// [`document_text`](crate::document_text), [`document_format`](crate::document_format),
/// [`document_objects`](crate::document_objects) and [`document_review`](crate::document_review),
/// [`edit_deck`](Session::edit_deck),
/// [`write_deck_from`](Session::write_deck_from), the edits of [`deck_slides`](crate::deck_slides),
/// [`deck_text`](crate::deck_text) and [`deck_objects`](crate::deck_objects),
/// [`replace`](Session::replace), [`save_as`](Session::save_as), [`copy_as_xlsx`](Session::copy_as_xlsx),
/// [`copy_as_docx`](Session::copy_as_docx), [`copy_as_pptx`](Session::copy_as_pptx) and
/// [`undo`](Session::undo). Each call is one finished save:
/// there is no unsaved state. All of them
///
/// 1. ask the [`BusyGuard`](crate::BusyGuard), take the file's lock and ask again;
/// 2. read the file and compare it with what the change was made for;
/// 3. work the change out in memory and check the result;
/// 4. record the old bytes in the [`RevisionStore`](crate::RevisionStore);
/// 5. put the new file in place in one step.
///
/// An error from any of them means that the file was not changed.
///
/// The calls read and parse files, so make them from a thread that may block.
#[derive(Clone)]
pub struct Session {
    inner: Arc<Inner>,
}

struct Inner {
    ports: Ports,
    limits: Limits,
    views: ViewCache,
    documents: DocumentCache,
    decks: DeckCache,
    finds: Finds,
    reads: Reads,
    /// The files between [`Session::open`] and [`Session::close`].
    open: Mutex<HashSet<PathBuf>>,
}

/// A file opened with [`Session::open`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Opened {
    /// The version that was read.
    pub version: Version,
    /// The names of its sheets, in tab order; none for a text document or a deck.
    pub sheet_names: Vec<String>,
}

pub(crate) fn version_of(path: &Path) -> Result<Version, SessionError> {
    Version::of_file(path).map_err(read_error)
}

impl Session {
    /// A session with no open files.
    pub fn new(ports: Ports, limits: Limits) -> Session {
        Session {
            inner: Arc::new(Inner {
                views: ViewCache::new(limits.clone()).with_clock(ports.clock.clone()),
                documents: DocumentCache::new(ports.clone(), limits.clone()),
                decks: DeckCache::new(ports.clone(), limits.clone()),
                ports,
                limits,
                finds: Finds::default(),
                reads: Reads::default(),
                open: Mutex::default(),
            }),
        }
    }

    pub(crate) fn ports(&self) -> &Ports {
        &self.inner.ports
    }

    pub(crate) fn limits(&self) -> &Limits {
        &self.inner.limits
    }

    pub(crate) fn reads(&self) -> &Reads {
        &self.inner.reads
    }

    pub(crate) fn emit(&self, event: SessionEvent) {
        if let Some(sink) = &self.inner.ports.events {
            sink.emit(event);
        }
    }

    fn open_files(&self) -> std::sync::MutexGuard<'_, HashSet<PathBuf>> {
        self.inner.open.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Opens a spreadsheet, a text document or a slide deck for viewing and emits [`SessionEvent::Opened`],
    /// unless it is open already. The other calls work without it; it tells the app that a viewer
    /// is there. A text document or a deck is not read yet: its first layout does that.
    pub fn open(&self, t: &Target) -> Result<Opened, SessionError> {
        let (version, sheet_names) = if is_layable(&t.path) {
            (self.document_version(t)?, Vec::new())
        } else if is_drawable(&t.path) {
            (self.drawable_version(t)?, Vec::new())
        } else {
            self.open_sheets(t)?
        };
        if self.open_files().insert(t.path.clone()) {
            self.emit(SessionEvent::Opened {
                path: t.path.clone(),
                version: version.clone(),
            });
        }
        Ok(Opened {
            version,
            sheet_names,
        })
    }

    fn open_sheets(&self, t: &Target) -> Result<(Version, Vec<String>), SessionError> {
        let kind = sheet::kind_of(&t.path, "Views are")?;
        let version = version_of(&t.path)?;
        let names = match kind {
            Kind::Csv => {
                let read = || self.inner.views.get_csv(&t.path);
                self.reading(&t.path).run(read)?;
                vec![CSV_SHEET_NAME.to_string()]
            }
            Kind::Workbook => {
                let read = || self.inner.views.get(&t.path);
                self.reading(&t.path).run(read)?.sheet_names()
            }
        };
        Ok((version, names))
    }

    /// Drops what is kept of a file and, when it was open, emits [`SessionEvent::Closed`]. A
    /// file that is not open is not an error. Never waits for a write.
    pub fn close(&self, t: &Target) {
        self.drop_views(&t.path);
        self.inner.views.choices.forget(&t.path);
        if self.open_files().remove(&t.path) {
            self.emit(SessionEvent::Closed {
                path: t.path.clone(),
            });
        }
    }

    /// `v`, with how the file at `path` is read when that was chosen.
    pub(crate) fn shown_version(&self, path: &Path, v: Version) -> Version {
        match sheet::kind_of(path, "") {
            Ok(Kind::Csv) => self.inner.views.choices.mark(path, v),
            _ => v,
        }
    }

    /// Drops what is kept of the file at `path`, whatever its version.
    pub(crate) fn drop_views(&self, path: &Path) {
        self.inner.views.invalidate(path);
        self.inner.documents.release(path);
        self.inner.decks.invalidate(path);
    }

    /// The geometry of a sheet.
    ///
    /// A large sheet that is not read yet answers with its first rows
    /// ([`complete`](SheetInfo::complete) is false) while another thread reads the rest, and
    /// [`SessionEvent::SheetReady`] brings the whole geometry. The event comes once for each
    /// read, however often the geometry is asked meanwhile, and may come before this returns. It
    /// comes once more when cells of the sheet then turn out to show a value that may be out of
    /// date, for a sheet that was whole at once too: the cells are to be asked for again. None comes
    /// of a read that [`cancel_reads`](Session::cancel_reads) ended.
    pub fn layout(&self, t: &Target, sheet: SheetRef<'_>) -> Result<SheetInfo, SessionError> {
        // From the start: a file closed before the thread runs is not read by it.
        let reading = self.reading(&t.path);
        let (info, pending) = self.layout_head(t, sheet)?;
        let Some(pending) = pending else {
            return Ok(info);
        };
        let (session, path, rest) = (self.clone(), t.path.clone(), pending.clone());
        let whole = info.complete;
        let reader = std::thread::Builder::new().name("sheet-rest".into());
        let started = reader.spawn(move || session.read_rest(&path, &rest, whole, &reading));
        match started {
            Ok(_) => Ok(info),
            // No thread to be had: read the rest now.
            Err(_) => self.complete_marked(&pending),
        }
    }

    /// Reads what is missing of a sheet that was answered `whole` or with its head, and says so.
    fn read_rest(&self, path: &Path, rest: &PendingSheet, whole: bool, reading: &Reading) {
        let ready = || {
            let layout = sheet::complete(&self.inner.views, rest, reading);
            // Whoever closed the file is gone, and one that opened it again has a read of its own.
            if matches!(layout, Err(SessionError::Cancelled)) {
                return;
            }
            self.emit(SessionEvent::SheetReady {
                path: path.to_path_buf(),
                version: rest.version.clone(),
                sheet: rest.index as u32,
                layout: layout.map(Box::new),
            });
        };
        if !whole {
            ready();
        }
        // Marks of a version that is gone are for nobody: the new one has its own.
        let current = || reading.run(|| version_of(path)).ok().as_ref() == Some(&rest.version);
        if current() && rest.wb.finish_marks(rest.index) && current() {
            ready();
        }
    }

    fn complete_marked(&self, p: &PendingSheet) -> Result<SheetInfo, SessionError> {
        p.wb.finish_marks(p.index);
        self.complete(p)
    }

    /// [`layout`](Session::layout) that always answers with the whole sheet, for callers that do
    /// not listen to events. It emits none.
    pub fn whole_layout(&self, t: &Target, sheet: SheetRef<'_>) -> Result<SheetInfo, SessionError> {
        let (info, pending) = self.layout_head(t, sheet)?;
        let pending = match pending {
            Some(p) => p,
            None if info.complete => return Ok(info),
            None => PendingSheet {
                wb: self
                    .reading(&t.path)
                    .run(|| self.inner.views.get(&t.path))?,
                path: t.path.clone(),
                index: info.sheet_index as usize,
                version: Version::from(info.file_version),
            },
        };
        self.complete_marked(&pending)
    }

    /// The layout without a thread for the rest: the caller runs [`Session::complete`].
    #[doc(hidden)]
    pub fn layout_head(
        &self,
        t: &Target,
        sheet: SheetRef<'_>,
    ) -> Result<(SheetInfo, Option<PendingSheet>), SessionError> {
        let kind = sheet::kind_of(&t.path, "Sheet layout is")?;
        // Read before the workbook: a file changed in between makes the next edit a conflict.
        let version = version_of(&t.path)?;
        let views = &self.inner.views;
        match kind {
            Kind::Csv => {
                let version = views.choices.mark(&t.path, version);
                let view = self.reading(&t.path).run(|| views.get_csv(&t.path))?;
                Ok((SheetInfo::of_csv(&view, &version), None))
            }
            Kind::Workbook => {
                let reading = self.reading(&t.path);
                let rows = self.inner.limits.head_rows;
                sheet::layout_head(views, &t.path, sheet, version, rows, &reading)
            }
        }
    }

    /// Reads the whole sheet of `p` and drops its head.
    #[doc(hidden)]
    pub fn complete(&self, p: &PendingSheet) -> Result<SheetInfo, SessionError> {
        sheet::complete(&self.inner.views, p, &self.reading(&p.path))
    }

    /// The cells of a window of a sheet, encoded as [`amba_office::xlsx::tile_codec`] describes,
    /// with numbers and dates shown the way of `locale`.
    ///
    /// With a `version`, a file that is no longer that version is a
    /// [`Conflict`](SessionError::Conflict), so a viewer does not mix cells of two versions.
    pub fn tile(
        &self,
        t: &Target,
        sheet: SheetRef<'_>,
        area: TileArea,
        locale: Locale,
        version: Option<&Version>,
    ) -> Result<Vec<u8>, SessionError> {
        let kind = sheet::kind_of(&t.path, "Tiles are")?;
        if u64::from(area.rows) * u64::from(area.cols) > self.inner.limits.tile_cells {
            return Err(SessionError::invalid(
                "too_large",
                format!("Tile too large: {} x {}", area.rows, area.cols),
            ));
        }
        let check = || match version {
            None => Ok(()),
            Some(want) => match self.shown_version(&t.path, version_of(&t.path)?) {
                now if now == *want => Ok(()),
                now => Err(SessionError::conflict(
                    Some(now),
                    format!("the tile was asked for version {want}"),
                )),
            },
        };
        check()?;
        let bytes = {
            let reading = self.reading(&t.path);
            sheet::tile(
                &self.inner.views,
                &t.path,
                kind,
                sheet,
                area,
                locale,
                &reading,
            )?
        };
        // Again: the file may have changed before it was read.
        check()?;
        Ok(bytes)
    }

    /// The cells of a sheet whose shown text or formula contains the query.
    pub fn find(
        &self,
        t: &Target,
        sheet: SheetRef<'_>,
        ask: &FindAsk<'_>,
    ) -> Result<FindMatches, SessionError> {
        let max = self.inner.limits.find_matches;
        let finds = &self.inner.finds;
        // The search's own token: closing the file ends the search.
        let token = finds.token_of(ask);
        let reading = self.reading_with(&t.path, token.clone());
        reading.run_until(|deadline| {
            let limits = amba_office::preview::Limits::default()
                .with_cancel(&token)
                .with_deadline(deadline);
            finds.find(&self.inner.views, &t.path, sheet, ask, max, &limits)
        })
    }

    /// Stops the search `id` (its running page and any later one). `release` also drops what is
    /// kept between searches, for when the find bar closes.
    pub fn cancel_find(&self, id: &str, release: bool) {
        self.inner.finds.cancel(id, release);
    }

    /// The charts, pictures and shapes of a sheet, drawn with the fonts of [`Ports::fonts`].
    /// They are kept until the file changes. Delimited files have none.
    pub fn charts(
        &self,
        t: &Target,
        sheet: SheetRef<'_>,
        locale: Locale,
    ) -> Result<Arc<SheetCharts>, SessionError> {
        if sheet::kind_of(&t.path, "Sheet charts are")? == Kind::Csv {
            return Ok(Arc::default());
        }
        let views = &self.inner.views;
        let which = format!("{sheet:?}\u{0}{locale:?}");
        let draw = || {
            let wb = views.get(&t.path)?;
            charts::draw(
                &wb,
                sheet.index_in(&wb)?,
                self.inner.ports.fonts.fonts(),
                locale,
            )
        };
        self.reading(&t.path)
            .run(|| views.charts(&t.path, &which, draw))
    }

    /// The list rule on a cell (`row`, `col`, from 0) with the values it offers, numbers and
    /// dates shown the way of `locale`; `None` for a cell without one. Read from the file as it
    /// is now. Only `.xlsx` and `.xlsm` files have list rules here.
    pub fn validation_list(
        &self,
        t: &Target,
        sheet: &str,
        row: u32,
        col: u32,
        locale: Locale,
    ) -> Result<Option<ValidationList>, SessionError> {
        self.reading(&t.path).run(|| match self.rules_of(t)? {
            Some(wb) => wb
                .validation_list_in(sheet, row, col, locale)
                .map_err(sheet::unreadable),
            None => Ok(None),
        })
    }

    /// Whether `value`, typed into a cell, is in the cell's list rule. The whole source is
    /// checked, also where [`validation_list`](Session::validation_list) stops
    /// ([`ValidationList::truncated`]); `None` for a cell without a list rule.
    pub fn validation_accepts(
        &self,
        t: &Target,
        sheet: &str,
        row: u32,
        col: u32,
        value: &str,
        locale: Locale,
    ) -> Result<Option<bool>, SessionError> {
        self.reading(&t.path).run(|| match self.rules_of(t)? {
            Some(wb) => wb
                .validation_list_contains_in(sheet, row, col, value, locale)
                .map_err(sheet::unreadable),
            None => Ok(None),
        })
    }

    /// The rule of data validation of a cell (`row`, `col`, from 0), of any kind, as a person types it by the
    /// signs of `locale`; `None` for a cell without one and for other files than `.xlsx` and `.xlsm`.
    pub fn cell_rule(
        &self,
        t: &Target,
        sheet: &str,
        row: u32,
        col: u32,
        locale: Locale,
    ) -> Result<Option<CellRule>, SessionError> {
        self.reading(&t.path).run(|| match self.rules_of(t)? {
            Some(wb) => plan_validation::cell_rule(&wb, sheet, row, col, locale),
            None => Ok(None),
        })
    }

    /// Whether the rule of a cell, of any kind, allows what is typed into it. `None` for a cell without a
    /// rule, and when it cannot be told: a formula is typed, or the rule asks for what is not calculated here.
    pub fn cell_allows(
        &self,
        t: &Target,
        sheet: &str,
        row: u32,
        col: u32,
        typed: &str,
        locale: Locale,
    ) -> Result<Option<bool>, SessionError> {
        self.reading(&t.path).run(|| match self.rules_of(t)? {
            Some(wb) => wb
                .data_rule_allows(sheet, row, col, typed, locale)
                .map_err(sheet::unreadable),
            None => Ok(None),
        })
    }

    /// The ranges that the dynamic-array formulas of a sheet fill, in file order; empty for
    /// files other than `.xlsx` and `.xlsm`.
    pub fn spill_ranges(&self, t: &Target, sheet: &str) -> Result<Vec<SpillRange>, SessionError> {
        self.reading(&t.path).run(|| match self.rules_of(t)? {
            Some(wb) => wb.spill_ranges(sheet).map_err(sheet::unreadable),
            None => Ok(Vec::new()),
        })
    }

    /// The workbook at `t` when its format is one whose list rules and spills are read.
    fn rules_of(&self, t: &Target) -> Result<Option<Arc<ViewWorkbook>>, SessionError> {
        let ext = t.path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !["xlsx", "xlsm"].iter().any(|x| ext.eq_ignore_ascii_case(x)) {
            return Ok(None);
        }
        self.inner.views.get(&t.path).map(Some)
    }

    /// The workbook at `t` as `amba_office` reads it, for what no other call answers: the format
    /// of a cell, the values a filter offers, the ranges of a print. It is kept in memory while the
    /// file is unchanged and read again when it is not. The answer is one state of the file and
    /// never changes; ask again rather than keep it. Not for `.csv` and `.tsv` files
    /// ([`csv_view`](crate::csv_view)).
    ///
    /// [`cancel_reads`](Session::cancel_reads) and [`Limits::read_time`] end the opening, not what is
    /// then done with the workbook, which reads each sheet when it is first asked for:
    /// [`with_workbook`](Session::with_workbook) is for that. A change is planned in
    /// [`plan_and_apply`](Session::plan_and_apply), whose reads nothing ends.
    pub fn workbook(&self, t: &Target) -> Result<Arc<ViewWorkbook>, SessionError> {
        self.reading(&t.path).run(|| self.inner.views.get(&t.path))
    }

    /// What `read` answers of the workbook at `t`: [`workbook`](Session::workbook) and all that is
    /// read from it, as one read for a viewer that [`cancel_reads`](Session::cancel_reads) and
    /// [`Limits::read_time`] end. Not for what a write relies on.
    pub fn with_workbook<T, E: From<SessionError>>(
        &self,
        t: &Target,
        read: impl FnOnce(&Arc<ViewWorkbook>) -> Result<T, E>,
    ) -> Result<T, E> {
        let get = || Ok(read(&self.inner.views.get(&t.path)?));
        self.reading(&t.path).run(get)?
    }

    /// The open files, for app writers that do not go through the session yet.
    #[doc(hidden)]
    pub fn views(&self) -> &ViewCache {
        &self.inner.views
    }

    /// The laid-out documents, for app code that does not go through the session yet.
    #[doc(hidden)]
    pub fn documents(&self) -> &DocumentCache {
        &self.inner.documents
    }

    /// The drawn decks, for app code that does not go through the session yet.
    #[doc(hidden)]
    pub fn decks(&self) -> &DeckCache {
        &self.inner.decks
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "late_marks_tests.rs"]
mod late_marks_tests;
