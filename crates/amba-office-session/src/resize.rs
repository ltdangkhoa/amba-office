//! [`Session::resize`]: column widths and row heights.
//!
//! A size changes no value. So the new sizes are written into the text of the one sheet, every
//! other part of the package is copied as it is, compressed, and a check of just the sizes says
//! that nothing else changed. In a large file this takes a fraction of the time of the engine,
//! which parses, recalculates and checks the whole workbook. The engine does what this does not
//! take: a row that is not in the sheet yet, and older formats. It also takes a workbook with
//! `TODAY()` or `NOW()` when the session has a clock, since every write saves their new values, unless
//! it refuses the workbook, as one with a sheet that is too large: then only the sizes are written.

use std::io::{Cursor, Read, Write};

use amba_office::activity::intent_xlsx;
use amba_office::edit::Edited;
use amba_office::gate_sizes::verify_size_patch;
use amba_office::xlsx::recalc::RecalcStats;
use amba_office::xlsx::scope::{EditScope, Obj};
use amba_office::xlsx::size_patch::{patch_sheet_sizes, PatchedSheet};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::cells::keep;
use crate::edit::{asks_for_time, converted, edit, refused, Format};
use crate::error::read_error;
use crate::plan_sizes::{check_sizes, plan_sizes, ColSize, RowSize};
use crate::write::{same_version, Made};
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

/// The sizes written into the text of the sheet `part`. `None` leaves it to the engine.
fn splice(
    input: &[u8],
    (sheet, part): (&str, &str),
    cols: &[ColSize],
    rows: &[RowSize],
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
    let cols: Vec<(u32, f64)> = cols.iter().map(|c| (c.col, c.width)).collect();
    let rows: Vec<(u32, Option<f64>)> = rows.iter().map(|r| (r.row, r.height)).collect();
    let Some(mut patch) = patch_sheet_sizes(&xml, &cols, &rows).map_err(refused)? else {
        return Ok(None);
    };
    let bytes =
        repackage(input, index, &patch.xml).map_err(|e| SessionError::failed(Stage::Write, e))?;
    let gate = verify_size_patch(input, &bytes, part, &xml, &patch.xml, &cols, &rows);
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
    if !cols.is_empty() {
        scope.object(sheet, Obj::ColWidths);
    }
    let edited = Edited {
        bytes,
        scope,
        applied: summary(sheet, cols.len(), rows.len()),
        recalc: RecalcStats::default(),
    };
    let mut made = Made::edited(edited, gate);
    made.report.fast = true;
    Ok(Some((made, patch)))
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
        let format = Format::of(&t.path)?;
        self.check_size(&t.path)?;
        let views = self.views();
        // A view that has to be read is read before the lock is taken, not to keep others out
        // for so long. What is wrong with it is said below, once the version is known.
        if Version::of_file(&t.path).ok().as_ref() == Some(base) {
            let _ = views.get(&t.path).map(|wb| wb.sheet(sheet).is_ok());
        }
        let mut w = self.begin(t, &Precondition::Version(base.clone()), m)?;
        let wb = views.get(&t.path)?;
        // Another program takes no lock: the view just read may be of a newer file.
        same_version(&Version::of_file(&w.file).map_err(read_error)?, base)?;
        let plan = plan_sizes(&wb, sheet, cols, rows)?;
        let entry = wb
            .sheets()
            .iter()
            .enumerate()
            .find(|(_, s)| s.name == sheet);

        let (now, _) = w.now.as_ref().ok_or(SessionError::NotFound)?;
        let other = converted(now, format, &t.path)?;
        w.intent(intent_xlsx(&plan.ops));
        let (now, _) = w.now.as_ref().ok_or(SessionError::NotFound)?;
        // One moment for what is written and for the view after it.
        let clock = self.ports().now();
        let engine = || {
            let input = other.as_deref().unwrap_or(now);
            let o = OpsOptions::default();
            edit(input, format, &plan.ops, o, clock, |_| Ok(()))
        };
        let plain = format == Format::Xlsx && other.is_none();
        let recalculated = match plain && clock.is_some() && asks_for_time(now) {
            true => engine().ok(),
            false => None,
        };
        let (made, patch) = if let Some(made) = recalculated {
            (made, None)
        } else {
            let spliced = match entry.and_then(|(i, s)| Some((i, s.part.as_deref()?))) {
                Some((i, part)) if plain => {
                    splice(now, (sheet, part), cols, rows)?.map(|(m, p)| (m, i, p))
                }
                _ => None,
            };
            match spliced {
                Some((made, index, patch)) => (made, Some((index, patch))),
                None => (engine()?, None),
            }
        };
        let write = w.finish(made, |views, file, version, _| {
            let Some((index, p)) = patch else { return };
            // A view that cannot be patched is read again on its next use.
            if let Ok(next) =
                wb.with_sheet_sizes_at(file, index, p.cols_xml.as_deref(), &p.row_tags)
            {
                keep(views, t, file, next.with_clock(clock), version);
            }
        })?;
        Ok(ResizeOutcome {
            write,
            previous_cols: plan.previous_cols,
            previous_rows: plan.previous_rows,
        })
    }
}

#[cfg(test)]
#[path = "resize_tests.rs"]
mod tests;
