//! What the page writes: typed cells, undo and a copy. Each call is a finished save.

use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use amba_office::numfmt::{Locale, NumberLocale};
use amba_office::verifier::refs::{edit_formula, RefEdit};
use amba_office_session::{
    Actor, CellBatch, CellEdit, EditedCell, Hash, RevisionId, SessionError, Target, Version,
    WriteMeta, WriteOutcome,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::OfficeError;
use crate::files::{format_of, target_of, FileInfo, TYPES};
use crate::Office;

/// The name of this side in the revisions.
pub(crate) const TOOL: &str = "amba-office";

/// Cells one paste writes at most.
pub const MAX_CELLS: usize = 200_000;

/// A typed or pasted cell, from 0.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CellInput {
    pub row: u32,
    pub col: u32,
    pub value: String,
    pub format: Option<String>,
    /// A formula that was stored plain, put back by an undo.
    #[serde(default)]
    pub plain: bool,
    /// The row and column a pasted formula was copied from: its relative references move along.
    pub from: Option<[u32; 2]>,
    /// The signs `value` was typed with, when they are not those of the call.
    pub numbers: Option<NumberLocale>,
    /// `value` was pasted: a foreign group of three stands between thousands.
    #[serde(skip)]
    pub pasted: bool,
}

impl From<CellInput> for CellEdit {
    fn from(c: CellInput) -> CellEdit {
        let moved = c.from.and_then(|from| {
            let formula = c.value.strip_prefix('=')?;
            Some(format!("={}", move_formula(formula, from, [c.row, c.col])))
        });
        let mut edit = CellEdit::new(c.row, c.col, moved.unwrap_or(c.value));
        edit.format = c.format;
        edit.plain = c.plain;
        edit.numbers = c.numbers;
        edit.pasted = c.pasted;
        edit
    }
}

/// `formula` as Excel writes it when its cell is copied from `from` to `to`. One with a
/// reference that would leave the sheet becomes `#REF!`.
fn move_formula(formula: &str, from: [u32; 2], to: [u32; 2]) -> String {
    let by = |i: usize| i64::from(to[i]) - i64::from(from[i]);
    let (drow, dcol) = (by(0), by(1));
    let shift = |f: &str, drow, dcol| edit_formula(f, &RefEdit::Translate { drow, dcol }, None);
    let moved = shift(formula, drow, dcol);
    // References stop at the first row and column. Then the way back leads elsewhere.
    if shift(&moved, -drow, -dcol) != shift(formula, 0, 0) {
        return "#REF!".into();
    }
    moved
}

/// A cell edit that is on the disk.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Edited {
    /// The base of the next edit. Empty when it is not known: no file has that version, so the
    /// next edit is a conflict and the page reads the file first.
    pub file_version: String,
    pub revision_id: Option<String>,
    pub cells: Vec<EditedCell>,
    pub recalculated: usize,
    pub wrapped: bool,
}

/// An undo that is on the disk.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Undone {
    pub file_version: String,
    pub revision_id: Option<String>,
}

/// A change of a text document or a deck that is on the disk.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Written {
    /// The base of the next write, empty when it is not known (see [`Edited`]).
    pub file_version: String,
    /// `None` when nothing was written.
    pub revision_id: Option<String>,
    /// What the change says of itself, such as where the caret goes.
    #[serde(flatten)]
    pub done: Map<String, Value>,
}

impl Written {
    /// `write`: `None` when there was nothing to write in the version `base`.
    pub(crate) fn of(base: &str, write: Option<&WriteOutcome>, done: Map<String, Value>) -> Self {
        Written {
            file_version: write.map_or_else(|| base.into(), version_text),
            revision_id: write.and_then(revision),
            done,
        }
    }
}

/// The most bytes of a picture that is put into a document or a deck.
pub(crate) const MAX_PICTURE: usize = 20 * 1024 * 1024;

pub(crate) fn check_picture(bytes: &[u8]) -> Result<(), OfficeError> {
    if bytes.len() <= MAX_PICTURE {
        return Ok(());
    }
    Err(OfficeError::invalid(
        "picture_too_large",
        format!("a picture has at most {} MB", MAX_PICTURE / 1024 / 1024),
    ))
}

/// The fields of `done`; none for `()`.
pub(crate) fn fields(done: &impl Serialize) -> Map<String, Value> {
    match serde_json::to_value(done) {
        Ok(Value::Object(fields)) => fields,
        _ => Map::new(),
    }
}

pub(crate) fn version_text(w: &WriteOutcome) -> String {
    let version = w.version.as_ref().map(Version::to_string);
    version.unwrap_or_default()
}

pub(crate) fn revision(w: &WriteOutcome) -> Option<String> {
    w.recorded.revision().map(|r| r.as_str().to_string())
}

/// Runs a write of `t` made on `base`.
///
/// When the page read `base` before the watcher saw it, another program changed the file and
/// the page was not told: its older undo steps would write over that change. So the watcher
/// tells it after all.
pub(crate) fn writing<T, E: Into<OfficeError>>(
    s: &Office,
    t: &Target,
    base: &Version,
    write: impl FnOnce() -> Result<T, E>,
) -> Result<T, OfficeError> {
    /// A write that panics leaves the watcher waiting for its end.
    struct Unwound<'a>(&'a Office, &'a Target);
    impl Drop for Unwound<'_> {
        fn drop(&mut self) {
            if std::thread::panicking() {
                self.0.watch.forget(&self.1.path);
            }
        }
    }
    let _running = s.writes.begin();
    let _unwound = Unwound(s, t);
    let told = s.watch.knows(&t.path, base);
    let out = write().map_err(Into::into)?;
    if let Some(key) = &t.store_key {
        s.store.tidy(key);
    }
    if !told {
        s.watch.forget(&t.path);
        s.look_now();
    }
    Ok(out)
}

pub fn edit_cells(
    s: &Office,
    id: &str,
    sheet: &str,
    cells: Vec<CellInput>,
    base: &str,
    locale: Locale,
) -> Result<Edited, OfficeError> {
    let t = s.files.writable_any(id)?;
    let base = Version::from(base);
    let cells: Vec<CellEdit> = cells.into_iter().map(Into::into).collect();
    let out = writing(s, &t, &base, || {
        let meta = WriteMeta::new(&Actor::Owner, TOOL);
        let batch = CellBatch::new(sheet, &cells, locale);
        s.session.edit_cells(&t, batch, &base, &meta)
    })?;
    Ok(Edited {
        file_version: version_text(&out.write),
        revision_id: revision(&out.write),
        cells: out.cells,
        recalculated: out.write.report.recalc.updated,
        wrapped: out.wrapped,
    })
}

pub fn undo(s: &Office, id: &str, rev: &str, base: &str) -> Result<Undone, OfficeError> {
    let t = s.files.writable_any(id)?;
    let (base, rev) = (Version::from(base), RevisionId::new(rev));
    let out = writing(s, &t, &base, || -> Result<_, SessionError> {
        let meta = WriteMeta::new(&Actor::Owner, TOOL);
        let out = s.session.undo(&t, &rev, &base, &meta)?;
        if let (Some(key), Some(_)) = (&t.store_key, &out.version) {
            s.store.put_back(key, &rev, &out.after_hash);
        }
        Ok(out)
    });
    let out = out.map_err(|e| match e.code.as_str() {
        // The file is there, or the write would not have begun; the copy is not.
        "not_found" if t.path.exists() => {
            OfficeError::invalid("undo_gone", "the copy to undo with is no longer kept")
        }
        _ => e,
    })?;
    Ok(Undone {
        file_version: version_text(&out),
        revision_id: revision(&out),
    })
}

/// Saves a copy of the file `id` as `to` and opens it. A file that exists is never written
/// over, whatever the person answered in the system's dialog.
pub fn save_copy(s: &Office, id: &str, to: &Path) -> Result<FileInfo, OfficeError> {
    let from = s.files.target(id)?;
    let mut to = to.to_path_buf();
    let (format, own) = (format_of(&to), format_of(&from.path));
    if format != own && !TYPES.contains(&format.as_str()) {
        // A name typed without its type, such as "Budget 1.2".
        let name = to.file_name().unwrap_or_default();
        let name = format!("{}.{own}", name.to_string_lossy());
        to.set_file_name(name);
    }
    let folder = to.parent().and_then(|p| p.canonicalize().ok());
    let (Some(folder), Some(name)) = (folder, to.file_name()) else {
        return Err(OfficeError::failed("write", "the folder does not exist"));
    };
    let to = target_of(folder.join(name));
    let _running = s.writes.begin();
    let meta = WriteMeta::new(&Actor::Owner, TOOL);
    let out = s.session.save_as(&from, &to, &meta);
    let out = out.map_err(|e| match e {
        SessionError::Conflict { .. } => OfficeError::invalid(
            "exists",
            "a file with this name exists, nothing was overwritten",
        ),
        SessionError::Invalid { ref code, .. } if code == "unsupported_type" => {
            OfficeError::invalid("other_type", "a copy keeps the type of its file")
        }
        e => e.into(),
    })?;
    // Another program that writes the source in place could have been copied half way.
    let source = std::fs::read(&from.path).map(|b| Hash::of(&b));
    if source.is_ok_and(|h| h != out.after_hash) {
        return Err(OfficeError::failed(
            "copy_changed",
            "the file changed while it was copied",
        ));
    }
    s.files.add_any(&to.path)
}

/// Counts the writes that are going on, so the app does not end in the middle of one.
#[derive(Default)]
pub struct Writes {
    state: Mutex<Running>,
    ended: Condvar,
}

#[derive(Default)]
struct Running {
    count: usize,
    last_end: Option<Instant>,
}

/// One write; it ends when this is dropped.
pub struct Write<'a>(&'a Writes);

impl Writes {
    fn state(&self) -> MutexGuard<'_, Running> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn begin(&self) -> Write<'_> {
        self.state().count += 1;
        Write(self)
    }

    /// Waits until nothing is written, at most `limit`.
    pub fn wait(&self, limit: Duration) {
        let busy = |r: &mut Running| r.count > 0;
        let _ = self.ended.wait_timeout_while(self.state(), limit, busy);
    }

    /// What the window does at `now`, `asked` to close and with the page's `answer`.
    pub fn may_close(&self, answer: Option<bool>, asked: Instant, now: Instant) -> Close {
        let running = self.state();
        if answer == Some(false) {
            return Close::Stay;
        }
        if running.count > 0 {
            return Close::Wait;
        }
        // A page that says nothing is stuck, unless its last write just ended.
        let since = running.last_end.map_or(asked, |end| end.max(asked));
        if answer == Some(true) || now.saturating_duration_since(since) >= CLOSE_AFTER {
            return Close::Now;
        }
        Close::Wait
    }
}

impl Drop for Write<'_> {
    fn drop(&mut self) {
        let mut running = self.0.state();
        running.count -= 1;
        running.last_end = Some(Instant::now());
        self.0.ended.notify_all();
    }
}

/// How long a page that does not answer may keep its window open.
pub const CLOSE_AFTER: Duration = Duration::from_secs(3);

/// What a window that was asked to close does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Close {
    /// It closes.
    Now,
    /// It asks again in a moment, as it does for an answer it does not know.
    Wait,
    /// A cell could not be saved. The person decides.
    Stay,
}
