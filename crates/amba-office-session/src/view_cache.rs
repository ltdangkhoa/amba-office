//! Open files of the spreadsheet views: a small LRU of [`ViewWorkbook`]s and [`CsvView`]s keyed
//! by path, modification time and size, so scrolling and paging a sheet never re-reads the file,
//! and a file changed on disk is read again. Charts drawn for a sheet are kept the same way, per
//! sheet and language. The head of a large sheet (`ViewWorkbook::sheet_head`) is kept per open
//! workbook and sheet until the whole sheet is read in the background.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::SystemTime;

use amba_office::xlsx::view::{SheetHead, ViewWorkbook};

use crate::csv_view::{self, Choices, CsvView};
use crate::error::read_error;
use crate::held;
use crate::held::there;
use crate::reads::go_on;
use crate::seen;
use crate::{legacy_sheet, unlock, Clock, Limits, OpenError, SessionError, SheetCharts};

#[derive(Clone, PartialEq, Eq)]
struct Key {
    path: PathBuf,
    mtime: Option<SystemTime>,
    size: u64,
}

#[derive(Clone)]
enum Entry {
    Workbook(Arc<ViewWorkbook>),
    Csv(Arc<CsvView>),
}

/// The open files of a session.
pub struct ViewCache {
    entries: Mutex<Vec<(Key, Entry)>>,
    /// Drawn charts: file version, `<sheet>\u{0}<locale>`, the answer.
    charts: Mutex<Vec<(Key, String, Arc<SheetCharts>)>>,
    /// Partial sheet heads: the open workbook, the sheet index, the head. Dropped when
    /// the whole sheet is read, or when the workbook leaves the cache.
    heads: Mutex<Vec<(Weak<ViewWorkbook>, usize, SheetHead)>>,
    limits: Limits,
    /// How delimited files are read.
    pub(crate) choices: Choices,
    /// The time for the workbooks opened here.
    clock: Option<Arc<dyn Clock>>,
}

/// The grid reads the whole workbook into memory, so its size is limited.
fn check_workbook_size(path: &Path, max: u64) -> Result<(), SessionError> {
    let size = there(|| std::fs::metadata(path)).map_err(read_error)?.len();
    if size > max {
        return Err(SessionError::over(
            "too_large",
            format!(
                "This file is {:.1} MB; the canvas grid opens workbooks up to {} MB",
                size as f64 / 1024.0 / 1024.0,
                max / 1024 / 1024
            ),
            max,
            Some(size),
        ));
    }
    Ok(())
}

/// An xlsx workbook, or an older format converted in memory; the file on disk is never changed.
fn open_workbook(path: &Path) -> Result<ViewWorkbook, SessionError> {
    read_workbook(path).map_err(|e| {
        // The reader has only the system's text for it.
        if held::unreadable(path) {
            held::busy()
        } else {
            e
        }
    })
}

/// The package in the encrypted file at `path`; `None` for any other file, which is not read.
fn read_encrypted(path: &Path) -> Result<Option<Vec<u8>>, SessionError> {
    let mut head = [0; 4];
    let read = there(|| std::fs::File::open(path)).and_then(|mut f| f.read_exact(&mut head));
    if read.is_err() || !unlock::is_compound(&head) {
        return Ok(None);
    }
    let bytes = seen::read(path).map_err(read_error)?;
    match unlock::is_package(&bytes) {
        true => Ok(Some(unlock::package(bytes)?)),
        false => Ok(None),
    }
}

fn read_workbook(path: &Path) -> Result<ViewWorkbook, SessionError> {
    let legacy = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(legacy_sheet::is_legacy);
    let wb = if legacy {
        ViewWorkbook::from_bytes(legacy_sheet::read_xlsx(path)?)
    } else {
        match read_encrypted(path)? {
            Some(package) => ViewWorkbook::from_bytes(package),
            None => {
                seen::note_package(path);
                ViewWorkbook::open(path)
            }
        }
    };
    wb.map_err(|e| OpenError::Unreadable(e).into())
}

impl ViewCache {
    pub(crate) fn new(limits: Limits) -> Self {
        Self {
            entries: Mutex::default(),
            charts: Mutex::default(),
            heads: Mutex::default(),
            limits,
            choices: Choices::default(),
            clock: None,
        }
    }

    pub(crate) fn with_clock(mut self, clock: Option<Arc<dyn Clock>>) -> Self {
        self.clock = clock;
        self
    }

    fn capacity(&self) -> usize {
        self.limits.open_files.max(1)
    }

    /// The workbook at `path`, opened now or reused when the file is unchanged.
    pub fn get(&self, path: &Path) -> Result<Arc<ViewWorkbook>, SessionError> {
        check_workbook_size(path, self.limits.workbook_bytes)?;
        match self.entry(
            path,
            |p| {
                let now = self.clock.as_ref().and_then(|c| c.local_time());
                Ok(Entry::Workbook(Arc::new(open_workbook(p)?.with_clock(now))))
            },
            |e| matches!(e, Entry::Workbook(_)),
        )? {
            Entry::Workbook(wb) => Ok(wb),
            Entry::Csv(_) => unreachable!("kind checked"),
        }
    }

    /// The CSV or TSV file at `path`, read now or reused when the file is unchanged.
    pub fn get_csv(&self, path: &Path) -> Result<Arc<CsvView>, SessionError> {
        match self.entry(
            path,
            |p| {
                let o = self.choices.options(p);
                let view = csv_view::open(p, self.limits.csv_bytes, &o)?;
                Ok(Entry::Csv(Arc::new(view)))
            },
            |e| matches!(e, Entry::Csv(_)),
        )? {
            Entry::Csv(v) => Ok(v),
            Entry::Workbook(_) => unreachable!("kind checked"),
        }
    }

    /// The charts of a sheet (`which` names the sheet and language), drawn by `draw` when the
    /// file changed since they were last drawn.
    pub(crate) fn charts(
        &self,
        path: &Path,
        which: &str,
        draw: impl FnOnce() -> Result<SheetCharts, SessionError>,
    ) -> Result<Arc<SheetCharts>, SessionError> {
        let key = Self::key(path)?;
        {
            let list = self.charts.lock().unwrap_or_else(|p| p.into_inner());
            if let Some((_, _, hit)) = list.iter().find(|(k, w, _)| *k == key && w == which) {
                return Ok(hit.clone());
            }
        }
        let drawn = Arc::new(draw()?);
        go_on()?;
        let mut list = self.charts.lock().unwrap_or_else(|p| p.into_inner());
        list.retain(|(k, w, _)| !(k.path == key.path && (w == which || *k != key)));
        list.insert(0, (key, which.to_string(), drawn.clone()));
        list.truncate(self.capacity() * 4);
        Ok(drawn)
    }

    fn key(path: &Path) -> Result<Key, SessionError> {
        let meta = there(|| std::fs::metadata(path)).map_err(read_error)?;
        Ok(Key {
            path: path.to_path_buf(),
            mtime: meta.modified().ok(),
            size: meta.len(),
        })
    }

    fn entry(
        &self,
        path: &Path,
        open: impl FnOnce(&Path) -> Result<Entry, SessionError>,
        kind: impl Fn(&Entry) -> bool,
    ) -> Result<Entry, SessionError> {
        let key = Self::key(path)?;
        {
            let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(i) = entries.iter().position(|(k, e)| *k == key && kind(e)) {
                let hit = entries.remove(i);
                let entry = hit.1.clone();
                entries.insert(0, hit);
                return Ok(entry);
            }
        }
        // Parsed outside the lock: another file's request is not held up by this one.
        let entry = open(path)?;
        go_on()?;
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        entries.retain(|(k, _)| k.path != key.path);
        entries.insert(0, (key, entry.clone()));
        entries.truncate(self.capacity());
        Ok(entry)
    }

    /// Puts `wb` in as the file at `path` as it is on disk now (after a write that
    /// patched the open workbook instead of reading the file again). Charts of the file are
    /// dropped: their anchors follow the column widths.
    pub fn replace(&self, path: &Path, wb: Arc<ViewWorkbook>) -> Result<(), SessionError> {
        let key = Self::key(path)?;
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        entries.retain(|(k, _)| k.path != key.path);
        entries.insert(0, (key, Entry::Workbook(wb)));
        entries.truncate(self.capacity());
        drop(entries);
        let mut charts = self.charts.lock().unwrap_or_else(|p| p.into_inner());
        charts.retain(|(k, _, _)| k.path != path);
        Ok(())
    }

    /// The workbook of `path` when it is open and still matches the file on disk.
    pub fn cached(&self, path: &Path) -> Option<Arc<ViewWorkbook>> {
        let key = Self::key(path).ok()?;
        let entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        entries.iter().find_map(|(k, e)| match e {
            Entry::Workbook(wb) if *k == key => Some(wb.clone()),
            _ => None,
        })
    }

    /// Drops the delimited files.
    pub(crate) fn drop_text(&self) {
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        entries.retain(|(_, e)| !matches!(e, Entry::Csv(_)));
    }

    /// Drops the file of `path` (after an edit), whatever its version.
    pub fn invalidate(&self, path: &Path) {
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        entries.retain(|(k, _)| k.path != path);
        let mut charts = self.charts.lock().unwrap_or_else(|p| p.into_inner());
        charts.retain(|(k, _, _)| k.path != path);
    }

    /// The kept partial head of sheet `index` of `wb`, while its whole read runs.
    pub(crate) fn head(&self, wb: &Arc<ViewWorkbook>, index: usize) -> Option<SheetHead> {
        let heads = self.live_heads();
        heads
            .iter()
            .find(|(w, i, _)| *i == index && Weak::ptr_eq(w, &Arc::downgrade(wb)))
            .map(|(_, _, h)| h.clone())
    }

    /// Keeps `head` for sheet `index` of `wb`. Returns the head to answer with and whether it
    /// is new (the caller then starts the whole read); a head kept already wins.
    pub(crate) fn put_head(
        &self,
        wb: &Arc<ViewWorkbook>,
        index: usize,
        head: SheetHead,
    ) -> (SheetHead, bool) {
        let mut heads = self.live_heads();
        let weak = Arc::downgrade(wb);
        if let Some((_, _, kept)) = heads
            .iter()
            .find(|(w, i, _)| *i == index && Weak::ptr_eq(w, &weak))
        {
            return (kept.clone(), false);
        }
        heads.push((weak, index, head.clone()));
        (head, true)
    }

    /// Drops the head of sheet `index` of `wb` (its whole read finished or failed).
    pub(crate) fn drop_head(&self, wb: &Arc<ViewWorkbook>, index: usize) {
        let weak = Arc::downgrade(wb);
        self.live_heads()
            .retain(|(w, i, _)| !(*i == index && Weak::ptr_eq(w, &weak)));
    }

    /// Drops the heads of the workbook at `path`: their whole reads are given up, so the next layout
    /// starts one of its own.
    pub(crate) fn drop_heads(&self, path: &Path) {
        let of_path: Vec<Weak<ViewWorkbook>> = {
            let entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
            let of_path = entries.iter().filter(|(k, _)| k.path == path);
            of_path
                .filter_map(|(_, e)| match e {
                    Entry::Workbook(wb) => Some(Arc::downgrade(wb)),
                    Entry::Csv(_) => None,
                })
                .collect()
        };
        self.live_heads()
            .retain(|(w, _, _)| !of_path.iter().any(|o| Weak::ptr_eq(o, w)));
    }

    /// The heads list, without those of workbooks no longer in the cache.
    fn live_heads(&self) -> std::sync::MutexGuard<'_, Vec<(Weak<ViewWorkbook>, usize, SheetHead)>> {
        let open: Vec<Weak<ViewWorkbook>> = {
            let entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
            entries
                .iter()
                .filter_map(|(_, e)| {
                    if let Entry::Workbook(wb) = e {
                        Some(Arc::downgrade(wb))
                    } else {
                        None
                    }
                })
                .collect()
        };
        let mut heads = self.heads.lock().unwrap_or_else(|p| p.into_inner());
        heads.retain(|(w, _, _)| open.iter().any(|o| Weak::ptr_eq(o, w)));
        heads
    }

    /// How many files are open.
    pub fn len(&self) -> usize {
        self.entries.lock().map(|e| e.len()).unwrap_or(0)
    }

    /// Whether no file is open.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[cfg(test)]
#[path = "view_cache_tests.rs"]
mod tests;
