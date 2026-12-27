//! [`Session::edit_cells`]: cells typed into a grid.

use std::path::Path;
use std::sync::Arc;

use amba_office::activity::intent_xlsx;
use amba_office::clock::LocalTime;
use amba_office::edit::edit_at;
use amba_office::numfmt::Locale;
use amba_office::xlsx::cell_patch::CellPatch;
use amba_office::xlsx::ops::{parse_ops, Op};
use amba_office::xlsx::view::{ViewSheet, ViewWorkbook};
use serde_json::Value;

use crate::cell_input::{clears_part_of_spill, typed};
use crate::edit::{checked, edit, refused, splice, Format};
use crate::sheet::{kind_of, unreadable, Kind};
use crate::text_edit::TextEdit;
use crate::view_cache::ViewCache;
use crate::{
    CellEdit, EditedCell, OpsOptions, Precondition, Session, SessionError, Target, Version,
    WriteMeta, WriteOutcome,
};

/// Cells typed into one sheet, for [`Session::edit_cells`].
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct CellBatch<'a> {
    /// The name of the sheet.
    pub sheet: &'a str,
    /// The cells, each at most once.
    pub cells: &'a [CellEdit],
    /// The language that typed dates and numbers are read in.
    pub locale: Locale,
}

impl<'a> CellBatch<'a> {
    /// `cells` typed into `sheet`.
    pub fn new(sheet: &'a str, cells: &'a [CellEdit], locale: Locale) -> CellBatch<'a> {
        CellBatch {
            sheet,
            cells,
            locale,
        }
    }
}

/// Typed cells, saved.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CellEditOutcome {
    /// The write.
    pub write: WriteOutcome,
    /// The cells with what was in them before.
    pub cells: Vec<EditedCell>,
    /// A line break turned wrapping on or made a row taller. Typing the previous text back does
    /// not undo that; [`Session::undo`] does.
    pub wrapped: bool,
}

/// The open view an edit starts from.
struct Held {
    wb: Arc<ViewWorkbook>,
    sheet: Arc<ViewSheet>,
    index: usize,
}

impl Held {
    fn open(views: &ViewCache, path: &Path, sheet: &str) -> Result<Held, SessionError> {
        let wb = views.get(path)?;
        let index = wb
            .sheet_index(sheet)
            .ok_or_else(|| SessionError::invalid("no_sheet", format!("no sheet named {sheet}")))?;
        let sheet = wb.sheet_at(index).map_err(unreadable)?;
        Ok(Held { wb, sheet, index })
    }
}

impl Session {
    /// Writes cells the way a person types them, and saves the file.
    ///
    /// `base` is the version the person was looking at, from
    /// [`layout`](Session::layout) or from the last write. The open view is carried over to the
    /// written version, so the grid can be drawn again without reading the file.
    pub fn edit_cells(
        &self,
        t: &Target,
        e: CellBatch<'_>,
        base: &Version,
        m: &WriteMeta<'_>,
    ) -> Result<CellEditOutcome, SessionError> {
        let max = self.limits().edit_cells;
        if e.cells.is_empty() {
            return Err(SessionError::invalid("no_cells", "no cell to write"));
        }
        if e.cells.len() > max {
            return Err(SessionError::invalid(
                "too_many_cells",
                format!("at most {max} cells per edit"),
            ));
        }
        if matches!(kind_of(&t.path, "Edits are"), Ok(Kind::Csv)) {
            let set = TextEdit::Set {
                cells: e.cells.to_vec(),
            };
            let out = self.edit_text(t, &[set], base, m)?;
            return Ok(CellEditOutcome {
                write: out.write,
                cells: out.cells,
                // The previous text typed back may lose the quotes the field had.
                wrapped: true,
            });
        }
        let format = Format::of(&t.path)?;
        let views = self.views();
        // A view that has to be read is read before the lock is taken, not to keep others out
        // for so long. What is wrong with it is said below, once the version is known.
        if Version::of_file(&t.path).ok().as_ref() == Some(base) {
            let _ = Held::open(views, &t.path, e.sheet);
        }
        let mut w = self.begin(t, &Precondition::Version(base.clone()), m)?;
        // The view of the version just compared. Should the file change after that, the write
        // is refused before the rename.
        let held = Held::open(views, &t.path, e.sheet)?;
        if clears_part_of_spill(&held.wb.spill_ranges(e.sheet).unwrap_or_default(), e.cells) {
            return Err(SessionError::invalid(
                "spill_part",
                "you can't change part of a spilled range; select its first cell, the one with \
                 the formula, to edit or clear it",
            ));
        }
        let typed = typed(&held.wb, &held.sheet, e.sheet, e.cells, e.locale).map_err(unreadable)?;
        let mut ops = parse_ops(&Value::Array(typed.ops)).map_err(refused)?;
        if !typed.grow.is_empty() {
            ops.push(Op::GrowRowHeight {
                sheet: e.sheet.to_string(),
                rows: typed.grow,
            });
        }
        w.intent(intent_xlsx(&ops));
        let (now, _) = w.now.as_ref().ok_or(SessionError::NotFound)?;
        let mut parsed = None;
        // One moment for what is written and for the view after it.
        let clock = self.ports().now();
        let made = 'made: {
            match format {
                Format::Xls | Format::Xlsb => {
                    edit(now, format, &ops, OpsOptions::default(), clock, |_| Ok(()))?
                }
                Format::Xlsx => match splice(now, &ops, clock)? {
                    Some(made) => made,
                    None => {
                        let edited = match edit_at(now, &ops, false, clock, |_| Ok(())) {
                            Ok(edited) => edited,
                            // Perhaps it was asked only for the values of today, and does not take the
                            // workbook.
                            Err(e) => match splice(now, &ops, None)?.filter(|_| clock.is_some()) {
                                Some(made) => break 'made made,
                                None => return Err(refused(e)),
                            },
                        };
                        // The new view is read while the check runs, and is ready before the
                        // write: a viewer that hears of the write finds it.
                        let (bytes, index) = (edited.bytes.clone(), held.index);
                        let reader = std::thread::Builder::new().name("edited-view".into());
                        let reading = reader.spawn(move || view_of(bytes, index, clock)).ok();
                        let made = checked(now, edited)?;
                        parsed = reading.and_then(|r| r.join().ok().flatten());
                        made
                    }
                },
            }
        };
        let write = w.finish(made, |views, file, version, patch| match (patch, parsed) {
            (Some(p), _) if p.index == held.index => {
                keep_patched(views, t, file, &held, (&p, clock), version)
            }
            (_, Some(wb)) => keep(views, t, file, wb, version),
            _ => {}
        })?;
        Ok(CellEditOutcome {
            write,
            cells: typed.cells,
            wrapped: typed.wrapped,
        })
    }
}

/// The view, at the moment of the write, of an edited package with sheet `index` read and marked; `None` when it does not open.
fn view_of(bytes: Vec<u8>, index: usize, clock: Option<LocalTime>) -> Option<ViewWorkbook> {
    let wb = ViewWorkbook::from_bytes(bytes).ok()?.with_clock(clock);
    // Nobody waits for the marks here, and the sheet is not shown without them for a moment.
    wb.sheet_at(index).ok()?;
    Some(wb)
}

/// Keeps `wb` as the view of `t`, unless the file is no longer the version `written`.
pub(crate) fn keep(
    views: &ViewCache,
    t: &Target,
    file: &Path,
    wb: ViewWorkbook,
    written: &Version,
) {
    if views.replace(&t.path, Arc::new(wb)).is_err()
        || Version::of_file(file).ok().as_ref() != Some(written)
    {
        views.invalidate(&t.path);
    }
}

/// Keeps the open view with the edited sheet patched, and its other sheets as they are. A sheet
/// the engine cannot patch with certainty is read again on its next use.
fn keep_patched(
    views: &ViewCache,
    t: &Target,
    file: &Path,
    held: &Held,
    (patch, clock): (&CellPatch, Option<LocalTime>),
    written: &Version,
) {
    if let Ok((wb, _)) = held
        .wb
        .with_sheet_cells_patched(file, patch, Some(&held.sheet))
    {
        keep(views, t, file, wb.with_clock(clock), written);
    }
}

/// Keeps `wb`, the view of the file before formats were spliced into it. Its edited sheet is
/// patched like one with typed cells; with other merged ranges it is read again on its next use.
pub(crate) fn keep_styled(
    views: &ViewCache,
    t: &Target,
    file: &Path,
    wb: &ViewWorkbook,
    (patch, merges_changed, clock): (&CellPatch, bool, Option<LocalTime>),
    written: &Version,
) {
    let next = if merges_changed {
        wb.with_sheet_cells_at(file, patch.index)
    } else {
        let patched = wb.with_sheet_cells_patched(file, patch, None);
        patched.map(|(wb, _)| wb)
    };
    if let Ok(next) = next {
        keep(views, t, file, next.with_clock(clock), written);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    fn long_book(rows: u32) -> Vec<u8> {
        let mut wb = rust_xlsxwriter::Workbook::new();
        let ws = wb.add_worksheet();
        for r in 0..rows {
            ws.write_number(r, 0, f64::from(r)).unwrap();
        }
        wb.save_to_buffer().unwrap()
    }

    /// A file changed on disk right after our write is not served from the parsed package.
    #[test]
    fn a_view_is_not_kept_for_a_file_changed_since() {
        let dir = TestDir::new();
        let path = dir.path().join("a.xlsx");
        let views = ViewCache::new(crate::Limits::default());
        let t = Target::without_revisions(&path);
        std::fs::write(&path, long_book(10)).unwrap();
        let view = view_of(std::fs::read(&path).unwrap(), 0, None).unwrap();
        let stale = Version::of_file(&path).unwrap();
        std::fs::write(&path, long_book(400)).unwrap();
        keep(&views, &t, &path, view, &stale);
        assert!(views.cached(&path).is_none());
        // The current version, as written.
        let view = view_of(std::fs::read(&path).unwrap(), 0, None).unwrap();
        keep(&views, &t, &path, view, &Version::of_file(&path).unwrap());
        let kept = views.cached(&path).unwrap().sheet_at(0).unwrap();
        assert_eq!(kept.used_range().unwrap().last_row, 399);
    }
}
