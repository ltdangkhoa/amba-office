//! [`Session::resize`]: column widths and row heights, and [`Session::hide_lines`]: rows and columns
//! hidden and shown again.
//!
//! A size changes no value. So the new sizes are written into the text of the one sheet, every
//! other part of the package is copied as it is, compressed, and a check of just the sizes says
//! that nothing else changed. In a large file this takes a fraction of the time of the engine,
//! which parses, recalculates and checks the whole workbook. The engine does what this does not
//! take: a row that is not in the sheet yet, and older formats. It also takes a workbook with
//! `TODAY()` or `NOW()` when the session has a clock, since every write saves their new values, unless
//! it refuses the workbook, as one with a sheet that is too large: then only the sizes are written.
//! The same goes for a workbook whose formulas leave hidden rows out (`SUBTOTAL`, `AGGREGATE`) when rows
//! are hidden or shown.

use std::io::{Cursor, Read, Write};
use std::ops::RangeInclusive;
use std::sync::Arc;

use amba_office::activity::intent_xlsx;
use amba_office::edit::Edited;
use amba_office::gate::GateReport;
use amba_office::gate_sizes::{verify_hidden_patch, verify_size_patch};
use amba_office::verifier::refs::col_to_letters;
use amba_office::xlsx::hide_lines::{patch_hidden, HiddenLines};
use amba_office::xlsx::ops::Op;
use amba_office::xlsx::recalc::RecalcStats;
use amba_office::xlsx::scope::{EditScope, Obj};
use amba_office::xlsx::size_patch::{patch_sheet_sizes, PatchedSheet};
use amba_office::xlsx::sort::Rect;
use amba_office::xlsx::view::ViewWorkbook;
use amba_office::xlsx::Workbook;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::cell_area::{MAX_COLS, MAX_ROWS};
use crate::cells::keep;
use crate::edit::{converted, edit, refused, Format};
use crate::error::read_error;
use crate::plan_filter::sheet_filters;
use crate::plan_sizes::{check_sizes, plan_sizes, ColSize, RowSize};
use crate::plan_sort::sheet_of;
use crate::plan_structure::StructureAxis;
use crate::write::{same_version, Made, Writing};
use crate::{
    OpsOptions, Precondition, Session, SessionError, Stage, Target, Version, WriteMeta,
    WriteOutcome,
};

/// The compression of the rewritten sheet: the fastest, which keeps a sheet of 50 MB in the
/// tens of milliseconds and the file within a few percent of the usual size.
const SHEET_LEVEL: i64 = 1;

/// Columns and rows, resized.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ResizeOutcome {
    /// The write.
    pub write: WriteOutcome,
    /// The width of each column before, 0 for a hidden one. Written back, it undoes the resize.
    pub previous_cols: Vec<f64>,
    /// The height each row was given before: 0 for a hidden one, `None` for one that fits its
    /// content.
    pub previous_rows: Vec<Option<f64>>,
}

/// Index of the zip entry `part` (exact, else in any case and with `\` as `/`).
fn entry_index(a: &ZipArchive<Cursor<&[u8]>>, part: &str) -> Option<usize> {
    let want = part.trim_start_matches('/');
    let same = |i: &usize| {
        let name = a.name_for_index(*i).and_then(Result::ok);
        name.is_some_and(|n| n.replace('\\', "/").eq_ignore_ascii_case(want))
    };
    a.index_for_name(want).or_else(|| (0..a.len()).find(same))
}

/// The package with `xml` in entry `index` and every other entry copied raw.
fn repackage(bytes: &[u8], index: usize, xml: &[u8]) -> Result<Vec<u8>, String> {
    let zerr = |e: zip::result::ZipError| e.to_string();
    let mut a = ZipArchive::new(Cursor::new(bytes)).map_err(zerr)?;
    let mut w = ZipWriter::new(Cursor::new(Vec::with_capacity(
        bytes.len() + bytes.len() / 8,
    )));
    w.set_raw_comment(a.comment().to_vec().into_boxed_slice())
        .map_err(zerr)?;
    for i in 0..a.len() {
        let f = a.by_index_raw(i).map_err(zerr)?;
        if i != index {
            w.raw_copy_file(f).map_err(zerr)?;
            continue;
        }
        let name = f.name().map_err(|e| e.to_string())?.to_string();
        let mut o = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .compression_level(Some(SHEET_LEVEL))
            .large_file(xml.len() as u64 >= u64::from(u32::MAX));
        if let Some(t) = f.last_modified() {
            o = o.last_modified_time(t);
        }
        if let Some(m) = f.unix_mode() {
            o = o.unix_permissions(m);
        }
        drop(f);
        w.start_file(name, o).map_err(zerr)?;
        w.write_all(xml).map_err(|e| e.to_string())?;
    }
    Ok(w.finish().map_err(zerr)?.into_inner())
}

/// What is written into the text of a sheet.
enum Lines<'a> {
    Sizes(&'a [ColSize], &'a [RowSize]),
    Hidden(&'a HiddenLines, bool),
}

impl Lines<'_> {
    /// Whether columns change.
    fn cols(&self) -> bool {
        match self {
            Lines::Sizes(cols, _) => !cols.is_empty(),
            Lines::Hidden(lines, _) => matches!(lines, HiddenLines::Cols(_)),
        }
    }

    /// The new text of the sheet, and the check of it in the package that `write` makes. `None` leaves
    /// it to the engine.
    fn patch(
        &self,
        input: &[u8],
        part: &str,
        xml: &[u8],
        write: impl FnOnce(&[u8]) -> Result<Vec<u8>, SessionError>,
    ) -> Result<Option<(PatchedSheet, Vec<u8>, GateReport)>, SessionError> {
        Ok(match self {
            Lines::Sizes(cols, rows) => {
                let cols: Vec<(u32, f64)> = cols.iter().map(|c| (c.col, c.width)).collect();
                let rows: Vec<(u32, Option<f64>)> =
                    rows.iter().map(|r| (r.row, r.height)).collect();
                let Some(p) = patch_sheet_sizes(xml, &cols, &rows).map_err(refused)? else {
                    return Ok(None);
                };
                let bytes = write(&p.xml)?;
                let gate = verify_size_patch(input, &bytes, part, xml, &p.xml, &cols, &rows);
                Some((p, bytes, gate))
            }
            Lines::Hidden(lines, hidden) => {
                let Some(p) = patch_hidden(xml, lines, *hidden).map_err(refused)? else {
                    return Ok(None);
                };
                let bytes = write(&p.xml)?;
                let gate = verify_hidden_patch(input, &bytes, part, xml, &p.xml, lines, *hidden);
                Some((p, bytes, gate))
            }
        })
    }
}

/// `lines` written into the text of the sheet `part`. `None` leaves it to the engine.
fn splice(
    input: &[u8],
    (sheet, part): (&str, &str),
    lines: &Lines<'_>,
    applied: Vec<String>,
) -> Result<Option<(Made, PatchedSheet)>, SessionError> {
    let unread = |e: String| SessionError::failed(Stage::Read, e);
    let (index, xml) = {
        let mut a = ZipArchive::new(Cursor::new(input))
            .map_err(|e| unread(format!("not an xlsx package: {e}")))?;
        let Some(index) = entry_index(&a, part) else {
            return Ok(None);
        };
        let mut f = a.by_index(index).map_err(|e| unread(e.to_string()))?;
        let mut xml = Vec::with_capacity(f.size() as usize);
        f.read_to_end(&mut xml).map_err(read_error)?;
        (index, xml)
    };
    let write = |new: &[u8]| {
        repackage(input, index, new).map_err(|e| SessionError::failed(Stage::Write, e))
    };
    let Some((mut patch, bytes, gate)) = lines.patch(input, part, &xml, write)? else {
        return Ok(None);
    };
    if !gate.ok {
        return Err(SessionError::invalid(
            "verification",
            format!(
                "verification failed, nothing was written: {}",
                gate.problems.join("; ")
            ),
        ));
    }
    patch.xml = Vec::new();
    let mut scope = EditScope::default();
    if lines.cols() {
        scope.object(sheet, Obj::ColWidths);
    }
    let edited = Edited {
        bytes,
        scope,
        applied,
        recalc: RecalcStats::default(),
    };
    let mut made = Made::edited(edited, gate);
    made.report.fast = true;
    Ok(Some((made, patch)))
}

/// Whether `input` has values that such a write changes: of the time, when the session has a clock, and of
/// hidden rows, when `rows` are hidden or shown.
fn values_change(input: &[u8], clock: bool, rows: bool) -> bool {
    (clock || rows)
        && Workbook::open(input.to_vec()).is_ok_and(|mut wb| {
            (clock && wb.may_ask_for_time() == Ok(true))
                || (rows && wb.may_read_hidden_rows() == Ok(true))
        })
}

/// One line for each kind of size, for the revision.
fn summary(sheet: &str, cols: usize, rows: usize) -> Vec<String> {
    let mut done = Vec::new();
    if cols > 0 {
        done.push(format!("{sheet}: set {cols} column width(s)"));
    }
    if rows > 0 {
        done.push(format!("{sheet}: set {rows} row height(s)"));
    }
    done
}

impl Session {
    /// Hides `count` rows or columns of `sheet` from `at` (from 0), or shows them again with the height
    /// or width they had, and saves the file, as one step to undo. `base` as in [`resize`](Self::resize).
    ///
    /// Rows that a filter hides stay hidden: as in Excel, they come back when the filter is cleared. When
    /// only such rows would be shown, the call is refused (`filtered_rows`).
    #[allow(clippy::too_many_arguments)]
    pub fn hide_lines(
        &self,
        t: &Target,
        sheet: &str,
        axis: StructureAxis,
        (at, count): (u32, u32),
        hidden: bool,
        base: &Version,
        m: &WriteMeta<'_>,
    ) -> Result<WriteOutcome, SessionError> {
        let (op, lines) = hide_op(sheet, axis, at, count, hidden)?;
        let (mut ops, mut lines) = (vec![op], Some(lines));
        let (w, wb, format) = self.begin_lines(t, base, sheet, m)?;
        if wb.sheet_index(sheet).is_none() {
            return Err(SessionError::invalid(
                "no_sheet",
                format!("no sheet named {sheet}"),
            ));
        }
        if let (false, StructureAxis::Rows) = (hidden, axis) {
            if let Some(parts) = not_filtered(&wb, sheet, at..=at + count - 1)? {
                let made = parts.iter().map(|r| {
                    let count = r.end() - r.start() + 1;
                    hide_op(sheet, axis, *r.start(), count, false)
                });
                let made: Vec<_> = made.collect::<Result<_, _>>()?;
                lines = match &made[..] {
                    [(_, one)] => Some(one.clone()),
                    _ => None,
                };
                ops = made.into_iter().map(|(op, _)| op).collect();
            }
        }
        let did = if hidden { "hid" } else { "showed" };
        let what = match axis {
            StructureAxis::Rows => format!("rows {}:{}", at + 1, at + count),
            StructureAxis::Cols => format!(
                "columns {}:{}",
                col_to_letters(at),
                col_to_letters(at + count - 1)
            ),
        };
        let done = vec![format!("{sheet}: {did} {what}")];
        let rows = axis == StructureAxis::Rows;
        let lines = lines.as_ref().map(|l| Lines::Hidden(l, hidden));
        let what = (&ops[..], lines, rows, done);
        self.write_lines(w, t, format, (&wb, sheet), what)
    }

    /// Resizes columns and rows of `sheet` and saves the file, as one step to undo.
    ///
    /// `base` is the version the person was looking at. The open view is carried over to the
    /// written version where that is possible, so that the sheet can be drawn again without
    /// reading the file. [`shown_heights`](crate::plan_sizes::shown_heights) tells the heights of
    /// rows that fit their content.
    pub fn resize(
        &self,
        t: &Target,
        sheet: &str,
        cols: &[ColSize],
        rows: &[RowSize],
        base: &Version,
        m: &WriteMeta<'_>,
    ) -> Result<ResizeOutcome, SessionError> {
        check_sizes(cols, rows)?;
        let (w, wb, format) = self.begin_lines(t, base, sheet, m)?;
        let plan = plan_sizes(&wb, sheet, cols, rows)?;
        let shows = |(r, before): (&RowSize, &Option<f64>)| {
            (r.height == Some(0.0)) != (*before == Some(0.0))
        };
        let rows_hide = rows.iter().zip(&plan.previous_rows).any(shows);
        let done = summary(sheet, cols.len(), rows.len());
        let what = (
            &plan.ops[..],
            Some(Lines::Sizes(cols, rows)),
            rows_hide,
            done,
        );
        let write = self.write_lines(w, t, format, (&wb, sheet), what)?;
        Ok(ResizeOutcome {
            write,
            previous_cols: plan.previous_cols,
            previous_rows: plan.previous_rows,
        })
    }

    /// Starts a write of the version `base`, with the view of it.
    fn begin_lines<'a>(
        &'a self,
        t: &'a Target,
        base: &Version,
        sheet: &str,
        m: &'a WriteMeta<'a>,
    ) -> Result<(Writing<'a>, Arc<ViewWorkbook>, Format), SessionError> {
        let format = Format::of(&t.path)?;
        self.check_size(&t.path)?;
        let views = self.views();
        // A view that has to be read is read before the lock is taken, not to keep others out
        // for so long. What is wrong with it is said below, once the version is known.
        if Version::of_file(&t.path).ok().as_ref() == Some(base) {
            let _ = views.get(&t.path).map(|wb| wb.sheet(sheet).is_ok());
        }
        let w = self.begin(t, &Precondition::Version(base.clone()), m)?;
        let wb = views.get(&t.path)?;
        // Another program takes no lock: the view just read may be of a newer file.
        same_version(&Version::of_file(&w.file).map_err(read_error)?, base)?;
        Ok((w, wb, format))
    }

    /// Writes `lines` of `sheet`: into the text of the sheet where that is enough, else with the engine,
    /// which applies `ops`; without `lines` always with the engine. `rows_hide`: rows are hidden or shown, which some formulas count.
    fn write_lines(
        &self,
        mut w: Writing<'_>,
        t: &Target,
        format: Format,
        (wb, sheet): (&ViewWorkbook, &str),
        (ops, lines, rows_hide, done): (&[Op], Option<Lines<'_>>, bool, Vec<String>),
    ) -> Result<WriteOutcome, SessionError> {
        let entry = wb
            .sheets()
            .iter()
            .enumerate()
            .find(|(_, s)| s.name == sheet);

        let (now, _) = w.now.as_ref().ok_or(SessionError::NotFound)?;
        let other = converted(now, format, &t.path)?;
        w.intent(intent_xlsx(ops));
        let (now, _) = w.now.as_ref().ok_or(SessionError::NotFound)?;
        // One moment for what is written and for the view after it.
        let clock = self.ports().now();
        let engine = || {
            let input = other.as_deref().unwrap_or(now);
            let o = OpsOptions::default();
            edit(input, format, ops, o, clock, |_| Ok(()))
        };
        let plain = format == Format::Xlsx && other.is_none();
        let recalculated = match plain && values_change(now, clock.is_some(), rows_hide) {
            true => engine().ok(),
            false => None,
        };
        let (made, patch) = if let Some(made) = recalculated {
            (made, None)
        } else {
            let at = entry.and_then(|(i, s)| Some((i, s.part.as_deref()?)));
            let spliced = match at.zip(lines.as_ref()) {
                Some(((i, part), lines)) if plain => {
                    splice(now, (sheet, part), lines, done)?.map(|(m, p)| (m, i, p))
                }
                _ => None,
            };
            match spliced {
                Some((made, index, patch)) => (made, Some((index, patch))),
                None => (engine()?, None),
            }
        };
        w.finish(made, |views, file, version, _| {
            let Some((index, p)) = patch else { return };
            // A view that cannot be patched is read again on its next use.
            if let Ok(next) =
                wb.with_sheet_sizes_at(file, index, p.cols_xml.as_deref(), &p.row_tags)
            {
                keep(views, t, file, next.with_clock(clock), version);
            }
        })
    }
}

/// The operation that hides or shows `count` rows or columns from `at`, and the lines themselves.
/// `rows` of `sheet` without the data rows of the filters that are at work, or `None` when there is no
/// such filter among them.
fn not_filtered(
    wb: &ViewWorkbook,
    sheet: &str,
    rows: RangeInclusive<u32>,
) -> Result<Option<Vec<RangeInclusive<u32>>>, SessionError> {
    let found = sheet_filters(wb, sheet)?;
    let tables = found.tables.into_iter().filter_map(|t| t.filter);
    let mut filters: Vec<Rect> = (found.sheet.into_iter().chain(tables))
        .filter(|f| !f.columns.is_empty() && f.range.first_row < f.range.last_row)
        .map(|f| f.range)
        .filter(|r| r.first_row < *rows.end() && r.last_row >= *rows.start())
        .collect();
    if filters.is_empty() {
        return Ok(None);
    }
    filters.sort_by_key(|r| r.first_row);
    let (mut parts, mut next) = (vec![], *rows.start());
    for f in filters {
        if next <= f.first_row {
            parts.push(next..=f.first_row);
        }
        next = next.max(f.last_row + 1);
    }
    if next <= *rows.end() {
        parts.push(next..=*rows.end());
    }
    let s = sheet_of(wb, sheet)?;
    let hides = |r: &RangeInclusive<u32>| r.clone().any(|r| s.row_hidden(r));
    if !parts.iter().any(hides) {
        return Err(SessionError::invalid(
            "filtered_rows",
            "the rows are hidden by a filter",
        ));
    }
    Ok(Some(parts))
}

fn hide_op(
    sheet: &str,
    axis: StructureAxis,
    at: u32,
    count: u32,
    hidden: bool,
) -> Result<(Op, HiddenLines), SessionError> {
    let max = match axis {
        StructureAxis::Rows => MAX_ROWS,
        StructureAxis::Cols => MAX_COLS,
    };
    if count == 0 || at >= max || count > max - at {
        return Err(SessionError::invalid(
            "outside_sheet",
            format!("{count} rows or columns from index {at} are outside the sheet"),
        ));
    }
    let (sheet, last) = (sheet.to_string(), at + count - 1);
    Ok(match axis {
        StructureAxis::Rows => {
            let rows = Some(format!("{}:{}", at + 1, last + 1));
            let op = Op::SetLinesHidden {
                sheet,
                rows,
                cols: None,
                hidden,
            };
            (op, HiddenLines::Rows(at..=last))
        }
        StructureAxis::Cols => {
            let cols = Some(format!("{}:{}", col_to_letters(at), col_to_letters(last)));
            let op = Op::SetLinesHidden {
                sheet,
                rows: None,
                cols,
                hidden,
            };
            (op, HiddenLines::Cols(at..=last))
        }
    })
}

#[cfg(test)]
#[path = "resize_tests.rs"]
mod tests;
