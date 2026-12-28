//! Edits of spreadsheets as operations, and whole files: [`Session::apply_ops`],
//! [`Session::create`], [`Session::replace`], [`Session::save_as`] and [`Session::undo`].

use std::path::Path;

use amba_office::activity::intent_xlsx;
use amba_office::clock::LocalTime;
use amba_office::edit::{edit_at, edit_styles_at, Edited};
use amba_office::gate::verify_xlsx_edit;
use amba_office::xlsx::cell_patch::edit_cells_fast_at;
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::view::ViewWorkbook;
use amba_office::xlsx::{EResult, Workbook};

use crate::cells::keep_styled;
use crate::error::read_error;
use crate::older::{self, xls::SaveError, EditedXls};
use crate::same_content::same_content;
use crate::sheet::{kind_of, Kind};
use crate::write::{exists, port, same_version, Made, Writing};
use crate::{
    legacy_sheet, unlock, Actor, DocKind, Hash, Precondition, RevisionId, RevisionInfo,
    RevisionStore, Session, SessionError, Stage, StoreError, Target, Version, WriteMeta,
    WriteOutcome,
};

/// How [`Session::apply_ops`] applies its operations.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct OpsOptions {
    /// Size the columns of default width that the operations wrote values into.
    pub autofit: bool,
}

impl OpsOptions {
    /// With [`autofit`](OpsOptions::autofit) on or off.
    pub fn with_autofit(mut self, autofit: bool) -> Self {
        self.autofit = autofit;
        self
    }
}

/// A finished in-memory edit of an app that does not use operations.
#[doc(hidden)]
pub enum EditStep {
    /// An xlsx package, still to be checked against the original.
    Package(Box<Edited>),
    /// A `.xls`, checked by the engine that saved it.
    Xls(Box<EditedXls>),
}

/// The format a workbook is saved in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Xlsx,
    Xls,
    Xlsb,
}

impl Format {
    /// The format of `path` when workbooks of it can be edited.
    pub(crate) fn of(path: &Path) -> Result<Format, SessionError> {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        match ext.to_ascii_lowercase().as_str() {
            "xlsx" | "xlsm" => Ok(Format::Xlsx),
            "xls" => Ok(Format::Xls),
            "xlsb" => Ok(Format::Xlsb),
            _ => Err(SessionError::invalid(
                "unsupported_type",
                format!(
                    "{} is not an .xlsx/.xlsm/.xls/.xlsb workbook",
                    path.display()
                ),
            )),
        }
    }

    /// The format `bytes` are in, by their first bytes.
    fn of_bytes(bytes: &[u8]) -> Format {
        if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
            Format::Xls
        } else if bytes.starts_with(b"PK") && bytes.windows(15).any(|w| w == b"xl/workbook.bin") {
            Format::Xlsb
        } else {
            Format::Xlsx
        }
    }
}

/// `source` in the format of `dst`. An older workbook becomes an xlsx package; nothing becomes
/// an older one.
fn as_format(source: Vec<u8>, format: Format, dst: &Path) -> Result<Vec<u8>, SessionError> {
    let refuse = |ext: &str| {
        Err(SessionError::invalid(
            "unsupported_type",
            format!(
                "{} is .{ext}: only an .{ext} can be saved over it",
                dst.display()
            ),
        ))
    };
    match (Format::of_bytes(&source), format) {
        (have, want) if have == want => Ok(source),
        (_, Format::Xls) => refuse("xls"),
        (_, Format::Xlsb) => refuse("xlsb"),
        (Format::Xls, _) => Ok(legacy_sheet::to_xlsx("xls", &source)?),
        (Format::Xlsb, _) => Ok(legacy_sheet::to_xlsx("xlsb", &source)?),
        (Format::Xlsx, _) => Ok(source),
    }
}

/// A refusal of the engine: a bad operation, a cell that may not change.
pub(crate) fn refused(message: String) -> SessionError {
    SessionError::invalid("edit", message)
}

fn not_saved(e: SaveError) -> SessionError {
    SessionError::invalid(e.code, e.to_string())
}

fn saved(e: EditedXls) -> Made {
    let mut made = Made::edited(e.twin, e.gate);
    made.bytes = e.bytes;
    made
}

/// `edited` when the check against `input` lets it through.
pub(crate) fn checked(input: &[u8], edited: Edited) -> Result<Made, SessionError> {
    let gate = verify_xlsx_edit(input, &edited.bytes, &edited.scope);
    if !gate.ok {
        return Err(SessionError::invalid(
            "verification",
            format!(
                "verification failed, nothing was written: {}",
                gate.problems.join("; ")
            ),
        ));
    }
    Ok(Made::edited(edited, gate))
}

/// Applies `ops` to `input` at the moment `clock` and checks the result, saved in `format`.
pub(crate) fn edit(
    input: &[u8],
    format: Format,
    ops: &[Op],
    o: OpsOptions,
    clock: Option<LocalTime>,
    hook: impl FnOnce(&mut Workbook) -> EResult<()>,
) -> Result<Made, SessionError> {
    match format {
        Format::Xlsb => older::edit_xlsb_at(input, ops, clock, hook, |_| {})
            .map(saved)
            .map_err(not_saved),
        // A protected workbook keeps its password.
        Format::Xls => match unlock::key_for(input)? {
            Some(key) => older::edit_locked_xls_at(input, &key, ops, clock, hook),
            None => older::edit_xls_at(input, ops, clock, hook, |_| {}),
        }
        .map(saved)
        .map_err(not_saved),
        Format::Xlsx => {
            let edited = edit_at(input, ops, o.autofit, clock, hook).map_err(refused)?;
            checked(input, edited)
        }
    }
}

/// A batch of values written into the text of the sheet, with a check of just those cells.
/// `None` leaves it to the engine: the batch or the sheet is of a kind this does not take, or
/// the check refused the result (the engine and the full check then decide).
pub(crate) fn splice(
    input: &[u8],
    ops: &[Op],
    clock: Option<LocalTime>,
) -> Result<Option<Made>, SessionError> {
    let Some(out) = edit_cells_fast_at(input, ops, clock).map_err(refused)? else {
        return Ok(None);
    };
    let p = &out.patch;
    let gate = amba_office::gate_cells::verify_cell_patch(
        input,
        &out.bytes,
        &p.part,
        &p.orig_xml,
        &p.xml,
        ops,
        &p.recalculated,
    );
    if !gate.ok {
        return Ok(None);
    }
    let edited = Edited {
        bytes: out.bytes,
        scope: out.scope,
        applied: out.applied,
        recalc: out.recalc,
    };
    let mut made = Made::edited(edited, gate);
    made.report.fast = true;
    made.patch = Some(out.patch);
    Ok(Some(made))
}

/// A batch of cell formats and merges written into the text of the sheet, with a check of just
/// those, and whether merged ranges changed. `None` leaves it to the engine and the full check.
fn splice_styles(input: &[u8], ops: &[Op], clock: Option<LocalTime>) -> Option<(Made, bool)> {
    let out = edit_styles_at(input, ops, clock).ok()?;
    let mut made = Made::edited(out.edited, out.gate);
    made.report.fast = true;
    made.patch = Some(out.patch);
    Some((made, out.merges_changed))
}

/// A last change to the workbook by the caller, before it is saved.
type Hook<'a> = Box<dyn FnOnce(&mut Workbook) -> EResult<()> + 'a>;

/// `now`, the content of the file `dst`, in `format`; `None` when it is in it already, as a file is
/// whose content is what its name says.
pub(crate) fn converted(
    now: &[u8],
    format: Format,
    dst: &Path,
) -> Result<Option<Vec<u8>>, SessionError> {
    if Format::of_bytes(now) == format {
        return Ok(None);
    }
    as_format(now.to_vec(), format, dst).map(Some)
}

/// Whether `ops` only sort and `made` has the content of `now`: the rows were in order. A person
/// would have to undo such a sort before the change they see. New values of `TODAY()` and `NOW()`
/// alone are no change: `made` may have them from the moment `clock`.
fn sorted_already(now: &[u8], ops: &[Op], clock: Option<LocalTime>, made: &Made) -> bool {
    if ops.is_empty() || !ops.iter().all(|op| matches!(op, Op::SortRange { .. })) {
        return false;
    }
    if made.report.gate.changed_cells.is_empty() && same_content(now, &made.bytes) {
        return true;
    }
    if clock.is_none() || !asks_for_time(now) {
        return false;
    }
    let refreshed = edit_at(now, &[], false, clock, |_| Ok(()));
    refreshed.is_ok_and(|r| same_content(&r.bytes, &made.bytes))
}

/// Whether a formula of the package `input` may ask for the time.
pub(crate) fn asks_for_time(input: &[u8]) -> bool {
    Workbook::open(input.to_vec()).is_ok_and(|mut wb| wb.may_ask_for_time() == Ok(true))
}

/// Applies `ops` to `t`, the file of `w`, and writes it.
fn apply(
    mut w: Writing<'_>,
    t: &Target,
    format: Format,
    ops: &[Op],
    o: OpsOptions,
    hook: Option<Hook<'_>>,
) -> Result<WriteOutcome, SessionError> {
    let (now, _) = w.now.as_ref().ok_or(SessionError::NotFound)?;
    let other = converted(now, format, &t.path)?;
    w.intent(intent_xlsx(ops));
    let (now, _) = w.now.as_ref().ok_or(SessionError::NotFound)?;
    // One moment for what is written and for the view after it.
    let clock = w.clock();
    let plain = format == Format::Xlsx && other.is_none() && !o.autofit && hook.is_none();
    let mut styled = plain.then(|| splice_styles(now, ops, clock)).flatten();
    let mut engine = None;
    if styled.is_none() {
        let hook = hook.unwrap_or_else(|| Box::new(|_| Ok(())));
        let input = other.as_deref().unwrap_or(now);
        let made = edit(input, format, ops, o, clock, hook);
        if made.is_err() && plain && clock.is_some() {
            // The engine was asked only for the values of today, and does not take the workbook.
            styled = splice_styles(now, ops, None);
        }
        engine = Some(made);
    }
    if let Some((made, merges)) = styled {
        // The open view, if there is one: a write opens none.
        let open = w.views().cached(&t.path);
        return w.finish(made, |views, file, version, patch| {
            if let (Some(wb), Some(p)) = (open, patch) {
                keep_styled(views, t, file, &wb, (&p, merges, clock), version);
            }
        });
    }
    let made = engine.ok_or(SessionError::NotFound)??;
    if other.is_none() && w.by_owner() && sorted_already(now, ops, clock, &made) {
        return w.finish_unchanged(made.report);
    }
    w.finish(made, |_, _, _, _| {})
}

impl Session {
    /// Workbooks are read into memory as a whole.
    pub(crate) fn check_size(&self, path: &Path) -> Result<(), SessionError> {
        let size = std::fs::metadata(path).map_err(read_error)?.len();
        let max = self.limits().workbook_bytes;
        if size > max {
            return Err(SessionError::invalid(
                "too_large",
                format!("{} is larger than {} MB", path.display(), max / 1024 / 1024),
            ));
        }
        Ok(())
    }

    /// Applies `ops` to a workbook and saves it in its own format.
    ///
    /// With [`Precondition::Any`] the operations land on whatever the file holds when its lock
    /// is free, which is what an agent that states its whole change wants. A change made on a
    /// view of the file needs [`Precondition::Version`].
    pub fn apply_ops(
        &self,
        t: &Target,
        ops: &[Op],
        base: &Precondition,
        o: OpsOptions,
        m: &WriteMeta<'_>,
    ) -> Result<WriteOutcome, SessionError> {
        self.apply_hooked(t, ops, base, o, m, None)
    }

    /// [`apply_ops`](Session::apply_ops) with a last change to the workbook before it is saved.
    #[doc(hidden)]
    pub fn apply_ops_with(
        &self,
        t: &Target,
        ops: &[Op],
        base: &Precondition,
        o: OpsOptions,
        m: &WriteMeta<'_>,
        hook: impl FnOnce(&mut Workbook) -> EResult<()>,
    ) -> Result<WriteOutcome, SessionError> {
        self.apply_hooked(t, ops, base, o, m, Some(Box::new(hook)))
    }

    fn apply_hooked(
        &self,
        t: &Target,
        ops: &[Op],
        base: &Precondition,
        o: OpsOptions,
        m: &WriteMeta<'_>,
        hook: Option<Hook<'_>>,
    ) -> Result<WriteOutcome, SessionError> {
        let format = Format::of(&t.path)?;
        self.check_size(&t.path)?;
        let w = self.begin(t, base, m)?;
        apply(w, t, format, ops, o, hook)
    }

    /// Plans operations on the workbook as it was at version `base` and applies them, as one
    /// write.
    ///
    /// `plan` gets the view of the file, for the functions of [`plan_paste`](crate::plan_paste),
    /// [`plan_fill`](crate::plan_fill), [`plan_structure`](crate::plan_structure) and
    /// [`plan_sheets`](crate::plan_sheets). It runs with the file's lock held, so no other writer
    /// of this process comes between the plan and the write. A file that is not `base` any more
    /// is a [`Conflict`](SessionError::Conflict), and `plan` does not run. An error of `plan` is
    /// the error of the call, and nothing is written.
    ///
    /// Keep `plan` short, and do not write through the session in it: such a write is refused.
    /// What else it works out, such as the area of a paste, it can leave in a variable of the
    /// caller.
    ///
    /// ```no_run
    /// use amba_office_session::plan_fill::plan_fill;
    /// use amba_office_session::{
    ///     Actor, CellArea, OpsOptions, Session, SessionError, Target, Version, WriteMeta,
    /// };
    ///
    /// /// Fills the first ten rows of column A from its first cell. `seen` is the version the
    /// /// person was looking at. Answers the version to make the next change on.
    /// fn fill_down(s: &Session, t: &Target, seen: &Version) -> Result<Option<Version>, SessionError> {
    ///     let rows = |last_row| CellArea { first_row: 0, first_col: 0, last_row, last_col: 0 };
    ///     let meta = WriteMeta::new(&Actor::Owner, "grid");
    ///     let mut filled = 0;
    ///     let out = s.plan_and_apply(t, seen, OpsOptions::default(), &meta, |wb| {
    ///         let plan = plan_fill(wb, "Sheet1", rows(0), rows(9), false)?;
    ///         filled = plan.after.len();
    ///         Ok(plan.ops)
    ///     })?;
    ///     println!("filled {filled} cells");
    ///     Ok(out.version)
    /// }
    /// ```
    pub fn plan_and_apply(
        &self,
        t: &Target,
        base: &Version,
        o: OpsOptions,
        m: &WriteMeta<'_>,
        plan: impl FnOnce(&ViewWorkbook) -> Result<Vec<Op>, SessionError>,
    ) -> Result<WriteOutcome, SessionError> {
        let format = Format::of(&t.path)?;
        self.check_size(&t.path)?;
        let views = self.views();
        // A view that has to be read is read before the lock is taken, not to keep others out
        // for so long. What is wrong with it is said below, once the version is known.
        if Version::of_file(&t.path).ok().as_ref() == Some(base) {
            let _ = views.get(&t.path);
        }
        let w = self.begin(t, &Precondition::Version(base.clone()), m)?;
        let wb = views.get(&t.path)?;
        // Another program takes no lock: the view just read may be of a newer file.
        same_version(&Version::of_file(&w.file).map_err(read_error)?, base)?;
        let ops = port(|| plan(&wb))?;
        drop(wb);
        apply(w, t, format, &ops, o, None)
    }

    /// An in-memory edit that is not operations: `edit` gets the file's bytes.
    #[doc(hidden)]
    pub fn edit_by(
        &self,
        t: &Target,
        base: &Precondition,
        m: &WriteMeta<'_>,
        edit: impl FnOnce(&[u8]) -> Result<EditStep, SessionError>,
    ) -> Result<WriteOutcome, SessionError> {
        Format::of(&t.path)?;
        self.check_size(&t.path)?;
        let mut w = self.begin(t, base, m)?;
        w.intent(intent_xlsx(&[]));
        let (now, _) = w.now.as_ref().ok_or(SessionError::NotFound)?;
        let made = match edit(now)? {
            EditStep::Package(e) => checked(now, *e)?,
            EditStep::Xls(e) => saved(*e),
        };
        w.finish(made, |_, _, _, _| {})
    }

    /// Writes a new workbook: `from`, such as an empty workbook or a template, with `ops`
    /// applied. A file that is already there is a [`Conflict`](SessionError::Conflict).
    pub fn create(
        &self,
        t: &Target,
        from: Vec<u8>,
        ops: &[Op],
        o: OpsOptions,
        m: &WriteMeta<'_>,
    ) -> Result<WriteOutcome, SessionError> {
        self.write_from(t, from, ops, &Precondition::MustNotExist, o, m)
    }

    /// [`create`](Session::create) that may also write over a file, when `base` allows it. The
    /// file's own content is not part of the result. An encrypted package as `from` gives the file
    /// its password. A result without a password is refused, code `crypto_copy_unprotected`, when
    /// `from` or the file has one, until [`WriteMeta::unprotected`] says that this is wanted.
    pub fn write_from(
        &self,
        t: &Target,
        from: Vec<u8>,
        ops: &[Op],
        base: &Precondition,
        o: OpsOptions,
        m: &WriteMeta<'_>,
    ) -> Result<WriteOutcome, SessionError> {
        let format = Format::of(&t.path)?;
        let mut w = self.begin_from(t, base, m, &from)?;
        let from = as_format(unlock::package(from)?, format, &t.path)?;
        w.intent(intent_xlsx(ops));
        let made = edit(&from, format, ops, o, w.clock(), |_| Ok(()))?;
        w.finish(made, |_, _, _, _| {})
    }

    /// Replaces a file of any kind as a whole, or creates it. The bytes are written as they
    /// are: check them first, and use [`Precondition::Hash`] with the hash of the bytes they
    /// were made from, so that nobody's change in between is lost.
    ///
    /// A file with a password is replaced only by `bytes` that have one too. Others are refused,
    /// code `crypto_copy_unprotected`, until [`WriteMeta::unprotected`] says that this is wanted.
    pub fn replace(
        &self,
        t: &Target,
        bytes: Vec<u8>,
        base: &Precondition,
        m: &WriteMeta<'_>,
    ) -> Result<WriteOutcome, SessionError> {
        let mut w = self.begin_over(t, base, m)?;
        w.intent_whole();
        let summary = if w.now.is_some() {
            "replaced the file"
        } else {
            "created the file"
        };
        w.finish(Made::whole(&t.path, bytes, summary), |_, _, _, _| {})
    }

    /// Saves a copy of `from` as `to`, byte for byte. `to` must be of the same type and must
    /// not exist yet: writing over a file takes [`replace`](Session::replace), which says what
    /// it writes over.
    pub fn save_as(
        &self,
        from: &Target,
        to: &Target,
        m: &WriteMeta<'_>,
    ) -> Result<WriteOutcome, SessionError> {
        let ext = |t: &Target| {
            let e = t.path.extension().and_then(|e| e.to_str()).unwrap_or("");
            e.to_ascii_lowercase()
        };
        if ext(from) != ext(to) {
            return Err(SessionError::invalid(
                "unsupported_type",
                format!("a copy of a .{} file is a .{0} file too", ext(from)),
            ));
        }
        if to.path.symlink_metadata().is_ok() {
            return Err(exists(Version::of_file(&to.path).ok()));
        }
        // Without the lock: a writer replaces a file in one step, so this is one whole version.
        let bytes = std::fs::read(&from.path).map_err(read_error)?;
        self.replace(to, bytes, &Precondition::MustNotExist, m)
    }

    /// Puts back the file from before revision `rev`, and records that as a revision too.
    ///
    /// Only the actor that made the change may undo it, and only while the file still holds
    /// what the change wrote (the same content is enough, the bytes may differ after later
    /// changes were undone). Otherwise the later changes would be lost: that is a
    /// [`Conflict`](SessionError::Conflict) whose `current` is `base`.
    pub fn undo(
        &self,
        t: &Target,
        rev: &RevisionId,
        base: &Version,
        m: &WriteMeta<'_>,
    ) -> Result<WriteOutcome, SessionError> {
        let key = t.store_key.as_deref().ok_or(SessionError::NotFound)?;
        let base = match kind_of(&t.path, "") {
            Ok(Kind::Csv) => self.views().choices.unmark(&t.path, base)?,
            _ => base.clone(),
        };
        let mut w = self.begin_over(t, &Precondition::Version(base), m)?;
        // A password that was set or removed since is as much a change as any other.
        w.may_unprotect();
        let (info, mut snapshot) = w.store(|s| snapshot_of(s, key, rev, m.actor))?;
        let password_now = w.on_disk().and_then(unlock::header_id);
        let mut unchanged = info
            .after_hash
            .is_some_and(|after| w.hash_now() == Some(after));
        if !unchanged {
            // The content is compared without the password.
            w.decrypt()?;
            let written = info
                .after_hash
                .and_then(|after| w.store(|s| s.bytes_with_hash(key, &after)).ok().flatten());
            let password_then = written.as_deref().and_then(unlock::header_id);
            let written = written.and_then(|written| unlock::package(written).ok());
            let now = w.now.as_ref().map(|(now, _)| now);
            unchanged = matches!((now, written), (Some(now), Some(w)) if same_content(now, &w));
            if unchanged && password_now == password_then {
                // What the password was before the change comes back with the content.
                w.as_they_are();
            } else if unchanged {
                // Another program changed it since. The file keeps what it has now.
                snapshot = unlock::package(snapshot)?;
            }
        }
        let (_, version) = w.now.as_ref().ok_or(SessionError::NotFound)?;
        if !unchanged {
            return Err(SessionError::conflict(
                Some(version.clone()),
                "the file changed after that edit",
            ));
        }
        w.intent_whole();
        let mut made = Made::whole(&t.path, snapshot, format!("undo {rev}"));
        if info.kind != DocKind::Other {
            made.kind = info.kind;
        }
        let mut out = w.finish(made, |_, _, _, _| {})?;
        out.version = out.version.map(|v| self.shown_version(&t.path, v));
        Ok(out)
    }

    /// The bytes of the file `t` from before the change that `by` made with revision `rev`.
    pub(crate) fn bytes_before(
        &self,
        t: &Target,
        rev: &RevisionId,
        by: &Actor,
    ) -> Result<Vec<u8>, SessionError> {
        let key = t.store_key.as_deref().ok_or(SessionError::NotFound)?;
        let store = self.ports().revisions.as_ref();
        let store = store.ok_or(SessionError::NotFound)?;
        port(|| snapshot_of(&**store, key, rev, by)).map(|(_, bytes)| bytes)
    }
}

/// Revision `rev` and the bytes it keeps, when `by` made it and the bytes are the recorded ones.
fn snapshot_of(
    store: &dyn RevisionStore,
    key: &str,
    rev: &RevisionId,
    by: &Actor,
) -> Result<(RevisionInfo, Vec<u8>), SessionError> {
    let stored = |e: StoreError| match e {
        StoreError::NotFound => SessionError::NotFound,
        e => SessionError::failed(Stage::Record, e.to_string()),
    };
    let info = store.info(key, rev).map_err(stored)?;
    if info.actor != *by {
        return Err(SessionError::invalid(
            "not_yours",
            "a change is undone only by the one who made it",
        ));
    }
    let snapshot = store.snapshot(key, rev).map_err(stored)?;
    if Hash::of(&snapshot) != info.before_hash {
        return Err(stored(StoreError::Damaged));
    }
    Ok((info, snapshot))
}

#[cfg(test)]
#[path = "edit_styles_tests.rs"]
mod styles_tests;
