//! Changes to more than typed cells: fills, pastes, rows, columns and sheets.
//!
//! The session works out what one writes from the very file it writes (`plan_and_apply`), and
//! each is one revision to undo.

use amba_office::numfmt::Locale;
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::shift_cells::CellShift;
use amba_office::xlsx::view::{SheetState, ViewWorkbook};
use amba_office_session::plan_clear::plan_clear;
use amba_office_session::plan_fill::{
    check_put, plan_fill, plan_put, preview_fill, FillPreview, RawCell,
};
use amba_office_session::plan_paste::{plan_paste, CutSource, Paste, PasteCell};
use amba_office_session::plan_sheets::{check_sheets, plan_sheets, ref_errors_if_deleted, SheetOp};
use amba_office_session::plan_structure::{
    plan_shift, plan_structure, StructureAction, StructureAxis,
};
use amba_office_session::{
    unlock, Actor, CellArea, OpsOptions, Precondition, SessionError, TextEdit, Version, WriteMeta,
    WriteOutcome,
};
use serde::{Deserialize, Serialize};

use crate::edits::{edit_cells, revision, version_text, writing, CellInput, TOOL};
use crate::error::{Kind, OfficeError};
use crate::views::{self, SheetTab};
use crate::{blocking, text, App, Office, Result};

/// A change that is on the disk.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    /// The base of the next write, empty when it is not known (see `Edited`).
    pub file_version: String,
    pub revision_id: Option<String>,
    pub recalculated: usize,
}

impl From<&WriteOutcome> for Saved {
    fn from(w: &WriteOutcome) -> Saved {
        Saved {
            file_version: version_text(w),
            revision_id: revision(w),
            recalculated: w.report.recalc.updated,
        }
    }
}

/// Writes what `plan` makes of the file `id`, which the page read as `base`. Also answers what
/// `plan` returns beside its operations.
pub(crate) fn change<T>(
    s: &Office,
    id: &str,
    base: &str,
    plan: impl FnOnce(&ViewWorkbook) -> std::result::Result<(Vec<Op>, T), SessionError>,
) -> Result<(Saved, T)> {
    let t = s.files.writable(id)?;
    let base = Version::from(base);
    let mut extra = None;
    let out = writing(s, &t, &base, || {
        let meta = WriteMeta::new(&Actor::Owner, TOOL);
        let options = OpsOptions::default();
        s.session.plan_and_apply(&t, &base, options, &meta, |wb| {
            let (ops, more) = plan(wb)?;
            extra = Some(more);
            Ok(ops)
        })
    })?;
    let extra = extra.ok_or_else(|| OfficeError::failed("internal", "nothing was planned"))?;
    Ok((Saved::from(&out), extra))
}

/// Writes operations that need nothing of the file to be worked out.
pub(crate) fn apply(s: &Office, id: &str, ops: &[Op], base: &str) -> Result<WriteOutcome> {
    let t = s.files.writable(id)?;
    let base = Version::from(base);
    writing(s, &t, &base, || {
        let meta = WriteMeta::new(&Actor::Owner, TOOL);
        let base = Precondition::Version(base.clone());
        s.session
            .apply_ops(&t, ops, &base, OpsOptions::default(), &meta)
    })
}

// ─── Fill ───

/// A fill that is on the disk.
#[derive(Debug, Clone, Serialize)]
pub struct Filled {
    #[serde(flatten)]
    pub saved: Saved,
    pub before: Vec<RawCell>,
    /// The written cells, to fill again after an undo.
    pub after: Vec<RawCell>,
}

/// The dragged range and the range it is filled over.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Drag {
    pub source: CellArea,
    pub target: CellArea,
    /// Ctrl or ⌥ is held: a series is copied, a number counts up.
    pub toggle: bool,
}

pub fn fill(s: &Office, id: &str, sheet: &str, d: Drag, base: &str) -> Result<Filled> {
    let (saved, (before, after)) = change(s, id, base, |wb| {
        let plan = plan_fill(wb, sheet, d.source, d.target, d.toggle)?;
        Ok((plan.ops, (plan.before, plan.after)))
    })?;
    Ok(Filled {
        saved,
        before,
        after,
    })
}

pub fn put_cells(
    s: &Office,
    id: &str,
    sheet: &str,
    cells: &[RawCell],
    base: &str,
) -> Result<Saved> {
    check_put(cells)?;
    let done = change(s, id, base, |wb| Ok((plan_put(wb, sheet, cells)?, ())))?;
    Ok(done.0)
}

pub fn fill_preview(
    s: &Office,
    id: &str,
    sheet: &str,
    d: Drag,
    locale: Locale,
) -> Result<FillPreview> {
    let t = s.files.target(id)?;
    s.session.with_workbook(&t, |wb| {
        Ok(preview_fill(
            wb, sheet, d.source, d.target, d.toggle, locale,
        )?)
    })
}

#[tauri::command(async, rename = "fill")]
pub async fn fill_command(
    app: App<'_>,
    id: String,
    sheet: String,
    drag: Drag,
    base: String,
) -> Result<Filled> {
    blocking(app, move |s| fill(s, &id, &sheet, drag, &base)).await
}

#[tauri::command(async, rename = "put_cells")]
pub async fn put_cells_command(
    app: App<'_>,
    id: String,
    sheet: String,
    cells: Vec<RawCell>,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| put_cells(s, &id, &sheet, &cells, &base)).await
}

/// What the far end of a fill would show. Reads only.
#[tauri::command(async, rename = "fill_preview")]
pub async fn fill_preview_command(
    app: App<'_>,
    id: String,
    sheet: String,
    drag: Drag,
    locale: Option<Locale>,
) -> Result<FillPreview> {
    blocking(app, move |s| {
        fill_preview(s, &id, &sheet, drag, s.locale(locale))
    })
    .await
}

// ─── Paste ───

/// A paste as the page sends it: the cells are placed already.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Block {
    pub cells: Vec<PasteCell>,
    #[serde(default)]
    pub merges: Vec<CellArea>,
    #[serde(default)]
    pub values_only: bool,
    /// The cells to move, after a cut.
    #[serde(default)]
    pub cut: Option<CutSource>,
}

/// A paste that is on the disk.
#[derive(Debug, Clone, Serialize)]
pub struct Pasted {
    #[serde(flatten)]
    pub saved: Saved,
    pub area: CellArea,
    pub cells: usize,
}

impl Block {
    /// The cells as typed ones, when only values and formulas are pasted. A copied number is no
    /// typed one.
    fn typed(&self) -> Option<Vec<CellInput>> {
        if self.cells.iter().any(|c| c.raw.is_some()) {
            return None;
        }
        let looks = !self.merges.is_empty()
            || self
                .cells
                .iter()
                .any(|c| c.style.is_some() || c.style_from.is_some());
        let input = |c: &PasteCell| CellInput {
            row: c.row,
            col: c.col,
            value: c.value.clone(),
            format: None,
            from: c.from,
            plain: false,
            numbers: c.numbers,
            pasted: true,
        };
        (self.cut.is_none() && (self.values_only || !looks))
            .then(|| self.cells.iter().map(input).collect())
    }
}

/// Whether merged cells or the results of a formula lie in `area`. A paste treats them in ways
/// a typed cell does not.
fn meets_ranges(s: &Office, id: &str, sheet: &str, area: &CellArea) -> Result<bool> {
    let t = s.files.target(id)?;
    // The paste relies on it, so nothing ends this read.
    let wb = s.session.views().get(&t.path)?;
    let unreadable = |e: String| OfficeError::failed("read", e);
    // A sheet that is not there is refused by the write.
    let Some(index) = wb.sheet_index(sheet) else {
        return Ok(true);
    };
    let meets = |r0: u32, c0: u32, r1: u32, c1: u32| {
        r0 <= area.last_row && area.first_row <= r1 && c0 <= area.last_col && area.first_col <= c1
    };
    let shown = wb.sheet_at(index).map_err(unreadable)?;
    if shown
        .merges()
        .iter()
        .any(|m| meets(m.first_row, m.first_col, m.last_row, m.last_col))
    {
        return Ok(true);
    }
    let spills = wb.spill_ranges(sheet).map_err(unreadable)?;
    Ok(spills
        .iter()
        .any(|r| meets(r.first_row, r.first_col, r.last_row, r.last_col)))
}

pub fn paste(
    s: &Office,
    id: &str,
    sheet: &str,
    b: &Block,
    base: &str,
    locale: Locale,
) -> Result<Pasted> {
    let paste = Paste::new(sheet, &b.cells, locale)
        .with_merges(&b.merges)
        .with_values_only(b.values_only)
        .with_cut(b.cut.as_ref());
    // A paste of the wrong size is refused before the file is read.
    let area = paste.area()?;
    paste.moved()?;
    if text::is(s, id)? {
        return Ok(Pasted {
            saved: text::save(s, id, &text::pasted(b), base)?,
            area,
            cells: b.cells.len(),
        });
    }
    if let Some(cells) = b.typed() {
        // The way of typed cells is much the faster one in a large file.
        if !meets_ranges(s, id, sheet, &area)? {
            let done = edit_cells(s, id, sheet, cells, base, locale)?;
            return Ok(Pasted {
                saved: Saved {
                    file_version: done.file_version,
                    revision_id: done.revision_id,
                    recalculated: done.recalculated,
                },
                area,
                cells: b.cells.len(),
            });
        }
    }
    let (saved, area) = change(s, id, base, |wb| {
        let plan = plan_paste(wb, &paste)?;
        Ok((plan.ops, plan.area))
    })?;
    Ok(Pasted {
        saved,
        area,
        cells: b.cells.len(),
    })
}

#[tauri::command(async, rename = "paste")]
pub async fn paste_command(
    app: App<'_>,
    id: String,
    sheet: String,
    block: Block,
    base: String,
    locale: Option<Locale>,
) -> Result<Pasted> {
    blocking(app, move |s| {
        paste(s, &id, &sheet, &block, &base, s.locale(locale))
    })
    .await
}

// ─── Rows, columns and cells ───

/// `count` whole rows or columns from `at`.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct Lines {
    pub axis: StructureAxis,
    pub action: StructureAction,
    pub at: u32,
    pub count: u32,
}

pub fn change_lines(s: &Office, id: &str, sheet: &str, l: Lines, base: &str) -> Result<Saved> {
    if text::is(s, id)? {
        return text::save(s, id, &[text::lines(l)], base);
    }
    let done = change(s, id, base, |wb| {
        let ops = plan_structure(wb, sheet, l.axis, l.action, l.at, l.count)?;
        Ok((ops, ()))
    })?;
    Ok(done.0)
}

pub fn shift_cells(
    s: &Office,
    id: &str,
    sheet: &str,
    area: CellArea,
    shift: CellShift,
    base: &str,
) -> Result<Saved> {
    let done = change(s, id, base, |wb| {
        Ok((plan_shift(wb, sheet, area, shift)?, ()))
    })?;
    Ok(done.0)
}

/// Empties the values and formulas of `areas`. Formats, notes, links and rules stay.
pub fn clear(s: &Office, id: &str, sheet: &str, areas: &[CellArea], base: &str) -> Result<Saved> {
    if text::is(s, id)? {
        let areas = areas.to_vec();
        return text::save(s, id, &[TextEdit::Clear { areas }], base);
    }
    let done = change(s, id, base, |wb| Ok((plan_clear(wb, sheet, areas)?, ())))?;
    Ok(done.0)
}

/// Empties the selected cells.
#[tauri::command(async, rename = "clear")]
pub async fn clear_command(
    app: App<'_>,
    id: String,
    sheet: String,
    areas: Vec<CellArea>,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| clear(s, &id, &sheet, &areas, &base)).await
}

/// Inserts or deletes whole rows or columns.
#[tauri::command(async, rename = "change_lines")]
pub async fn change_lines_command(
    app: App<'_>,
    id: String,
    sheet: String,
    lines: Lines,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| change_lines(s, &id, &sheet, lines, &base)).await
}

/// Inserts cells (the others go right or down) or deletes them (the others come left or up).
#[tauri::command(async, rename = "shift_cells")]
pub async fn shift_cells_command(
    app: App<'_>,
    id: String,
    sheet: String,
    area: CellArea,
    shift: CellShift,
    base: String,
) -> Result<Saved> {
    blocking(app, move |s| {
        shift_cells(s, &id, &sheet, area, shift, &base)
    })
    .await
}

// ─── Sheets ───

/// A change of the sheets that is on the disk.
#[derive(Debug, Clone, Serialize)]
pub struct SheetsChanged {
    #[serde(flatten)]
    pub saved: Saved,
    pub sheets: Vec<SheetTab>,
    /// The sheet to show now.
    pub active: String,
}

/// What deleting a sheet breaks.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletePreview {
    /// Formulas, names and chart series that would become `#REF!`.
    pub ref_errors: usize,
}

pub fn change_sheets(s: &Office, id: &str, ops: &[SheetOp], base: &str) -> Result<SheetsChanged> {
    check_sheets(ops)?;
    let path = s.files.writable(id)?.path;
    let (saved, plan) = change(s, id, base, |wb| {
        let mut plan = plan_sheets(wb, &path, ops)?;
        Ok((std::mem::take(&mut plan.ops), plan))
    })?;
    // The change is written. A file that cannot be read now is one to read again, not a
    // change that failed.
    let sheets = views::written_tabs(s, id).map_err(|e| OfficeError {
        kind: Kind::Conflict,
        code: "conflict".into(),
        ..e
    })?;
    let sheets = sheets.sheets;
    let visible = sheets.iter().filter(|t| t.state == SheetState::Visible);
    let visible: Vec<&str> = visible.map(|t| t.name.as_str()).collect();
    Ok(SheetsChanged {
        active: plan.active_among(&visible),
        saved,
        sheets,
    })
}

pub fn sheet_delete_preview(s: &Office, id: &str, sheet: &str) -> Result<DeletePreview> {
    let t = s.files.target(id)?;
    let bytes = std::fs::read(&t.path).map_err(|e| OfficeError::failed("read", e.to_string()))?;
    let plain = unlock::plain(&bytes).map_err(SessionError::Open)?;
    let ref_errors = ref_errors_if_deleted(&t.path, plain.into_owned(), sheet)?;
    Ok(DeletePreview { ref_errors })
}

/// Adds, renames, deletes, copies, moves, hides, shows or colours sheets.
#[tauri::command(async, rename = "change_sheets")]
pub async fn change_sheets_command(
    app: App<'_>,
    id: String,
    ops: Vec<SheetOp>,
    base: String,
) -> Result<SheetsChanged> {
    blocking(app, move |s| change_sheets(s, &id, &ops, &base)).await
}

#[tauri::command(async, rename = "sheet_delete_preview")]
pub async fn sheet_delete_preview_command(
    app: App<'_>,
    id: String,
    sheet: String,
) -> Result<DeletePreview> {
    blocking(app, move |s| sheet_delete_preview(s, &id, &sheet)).await
}
