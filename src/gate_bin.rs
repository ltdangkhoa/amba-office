//! The binary save gate: checks a `.xls` written by [`crate::xls::save`] before it replaces
//! the original. The OOXML gate ([`crate::gate::verify_xlsx_edit`]) has already checked the
//! edit on the xlsx twin; this gate checks the binary that carries it:
//!
//! 1. **Container**: [`crate::cfb::validate`] finds no error, and every stream other than
//!    `Workbook` is byte-identical to the original.
//! 2. **Records**: each BOUNDSHEET points at a BOF, each sheet substream ends with its EOF,
//!    and each INDEX offset points at a DBCELL.
//! 3. **Ledger**: XFCRC and XFExt are unchanged, or all dropped when XFs were appended; the
//!    records the save does not own (everything but the cell tables, SST,
//!    EXTSST, BOUNDSHEET, INDEX, DIMENSIONS, RecalcId and a sheet's DEFAULTROWHEIGHT,
//!    DEFCOLWIDTH and STANDARDWIDTH) appear in the output byte-identical and in
//!    the same order, per substream: the globals and each sheet under its final name. A
//!    structural save also owns MERGEDCELLS, NAME, EXTERNSHEET, SUPBOOK and WINDOW1 (checked
//!    by the round trip instead); a deleted sheet's records leave with it, and a new sheet
//!    has none to keep. Its NOTE and MSODRAWING records are compared with their cell
//!    positions masked; the `gate_bin_drawing` module checks those positions. Page breaks,
//!    chart ranges and OBJ formulas are masked too, and checked by `gate_bin_refs`.
//! 4. **Round trip**: the output converted again ([`crate::xls::convert`]) shows the same
//!    cells as the edited twin: values, formulas, formula cached results and styles, on
//!    every sheet; column widths and formats, row heights and formats, default sizes and
//!    frozen panes too, since the save owns COLINFO, ROW, DEFAULTROWHEIGHT, DEFCOLWIDTH,
//!    STANDARDWIDTH, WINDOW2, PANE and SELECTION. Merged ranges and defined names match too,
//!    and so do the sheet states the save does not write (`xls::marks`: visibility, tab
//!    colour, hyperlinks, notes, threads, conditional formats and validations).
//!    Pivot tables (SxView, DConRef) are owned by a structural save and checked by
//!    `gate_bin_pivots`: their positions and sources against the twin's list.
//! 5. **Independent reader**: calamine reads the edited constant cells with the same values.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;

use crate::verifier::model_xlsx;
use crate::verifier::package::read_all;
use crate::verifier::refs::RefEdit;
use calamine::{Data, DataType as _, Reader, Xls};

use crate::gate_bin_drawing as drawing;
use crate::gate_bin_pivots;
use crate::gate_bin_refs;
use crate::xls;
use crate::xlsx::read::{Formulas, Value, Workbook};
use crate::xlsx::scope::{EditScope, Obj, Step};

/// The verdict on a binary save.
#[derive(Debug, Default)]
pub struct BinReport {
    /// `true` when `problems` is empty and the output may be written.
    pub ok: bool,
    /// Blocking findings, at most 20.
    pub problems: Vec<String>,
    /// The original's container was damaged and read leniently ([`crate::cfb::repairs`]); the
    /// output is a clean container, so the UI tells the user the file was repaired on save.
    pub repaired: bool,
}

pub use crate::xlsb::verify_save as verify_xlsb_save;

/// The `.doc` save gate (`doc::save::gate`), with [`BinReport::repaired`] set.
pub fn verify_doc_save(original: &[u8], edited_docx: &[u8], out: &[u8]) -> BinReport {
    crate::doc::save::gate::verify_save(original, edited_docx, out).repaired_from(original)
}

/// [`crate::ppt::verify_save`], with [`BinReport::repaired`] set.
pub fn verify_ppt_save(
    original: &[u8],
    base: &crate::ppt::Converted,
    edited_pptx: &[u8],
    out: &[u8],
    scope: &crate::pptx::ops::DeckScope,
) -> BinReport {
    let mut r =
        crate::ppt::verify_save(original, base, edited_pptx, out, scope).repaired_from(original);
    r.repaired |= !crate::ppt::repairs(original).is_empty();
    r
}

impl BinReport {
    pub(crate) fn done(mut self) -> Self {
        self.ok = self.problems.is_empty();
        self
    }

    /// Notes whether `original`'s container needed the lenient reader's repairs.
    pub(crate) fn repaired_from(mut self, original: &[u8]) -> Self {
        self.repaired = crate::cfb::repairs(original).is_ok_and(|r| !r.is_empty());
        self
    }

    pub(crate) fn fail(&mut self, why: impl Into<String>) {
        if self.problems.len() < 20 {
            self.problems.push(why.into());
        }
    }
}

/// Checks a password-protected save: `locked` keeps the original encryption header and opens
/// with `key` back to exactly `plain`, the workbook [`verify_xls_save`] already passed.
pub fn verify_relock(plain: &[u8], locked: &[u8], key: &crate::offcrypto::Key) -> BinReport {
    let mut r = BinReport::default();
    if crate::offcrypto::lock_of(locked) != Some(key.lock()) {
        r.fail("the saved file lost its password");
    }
    if crate::offcrypto::header_id(locked) != Some(key.header_id()) {
        r.fail("the saved file's encryption header changed");
    }
    match crate::offcrypto::unlock_with(locked, key) {
        Ok(back) if back == plain => {}
        Ok(_) => r.fail("the locked file opens to a different workbook"),
        Err(e) => r.fail(format!("the locked file does not open: {e}")),
    }
    r.ok = r.problems.is_empty();
    r
}

/// Checks `out`, the `.xls` saved from `original` with the edit `edited_xlsx`/`scope`.
pub fn verify_xls_save(
    original: &[u8],
    edited_xlsx: &[u8],
    out: &[u8],
    scope: &EditScope,
) -> BinReport {
    let mut r = BinReport::default();
    container(original, out, &mut r);
    match (xls::workbook(original), xls::workbook(out)) {
        (Ok(a), Ok(b)) => {
            records(&a, &b, &mut r);
            let structural = !scope.steps.is_empty() || scope.sheets_moved;
            let merges = structural || scope.objects.iter().any(|(_, o)| *o == Obj::Merges);
            match (
                opaque(&a, structural, merges),
                opaque(&b, structural, merges),
            ) {
                (Ok((x, sx)), Ok((y, sy))) => {
                    let x = renamed(x, scope);
                    let y: BTreeMap<String, Recs> = y
                        .into_iter()
                        .filter(|(k, _)| !scope.new_sheets.contains(k))
                        .collect();
                    if let Some(at) = x.keys().chain(y.keys()).find(|k| x.get(*k) != y.get(*k)) {
                        let at = if at.is_empty() {
                            "the globals".to_string()
                        } else {
                            format!("sheet {at}")
                        };
                        r.fail(format!(
                            "ledger: opaque records of {at} changed, moved or went missing"
                        ));
                    } else if !appended_only(&sx, &sy) {
                        r.fail("ledger: an existing font, number format or cell format changed")
                    }
                }
                (_, Err(e)) | (Err(e), _) => r.fail(format!("records: {e}")),
            }
            if structural {
                drawing::check_placed(&a, &b, scope, &mut r);
                gate_bin_refs::check_refs(&a, &b, scope, &mut r);
                gate_bin_pivots::check(&a, &b, edited_xlsx, scope, &mut r);
            }
            round_trip(&a, &b, edited_xlsx, out, structural, &mut r);
        }
        (_, Err(e)) | (Err(e), _) => r.fail(format!("workbook stream: {e}")),
    }
    guard_calamine(
        &mut r,
        || Xls::new(Cursor::new(original.to_vec())).is_ok() && !unordered_cells(original),
        |r| calamine_check(original, edited_xlsx, out, scope, r),
    );
    r.ok = r.problems.is_empty();
    r.repaired_from(original)
}

/// Runs the independent-reader `check`, which may panic inside calamine on odd files. A
/// panic counts only when calamine opens the original without one: a file it could never
/// read is not checked, as when it cannot open the original at all.
pub(crate) fn guard_calamine(
    r: &mut BinReport,
    opens_original: impl FnOnce() -> bool,
    check: impl FnOnce(&mut BinReport),
) {
    use std::panic::{catch_unwind, AssertUnwindSafe};
    let mut sub = BinReport::default();
    match catch_unwind(AssertUnwindSafe(|| check(&mut sub))) {
        Ok(()) => sub.problems.into_iter().for_each(|p| r.fail(p)),
        Err(e) => {
            if catch_unwind(AssertUnwindSafe(opens_original)).unwrap_or(false) {
                let why = e
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| e.downcast_ref::<&str>().copied())
                    .unwrap_or("no message");
                r.fail(format!("calamine panicked reading the output: {why}"));
            }
        }
    }
}

/// calamine sizes a sheet from its first and last cell record, an embedded chart's cached
/// values included, and panics when the last row is above the first. A sheet whose cell
/// records are out of row order (cells followed by a chart's values from row 1) reads only
/// by luck, and moving its rows can trip that through no fault of the save: such a file is
/// not checked by calamine, as one whose original panics.
fn unordered_cells(original: &[u8]) -> bool {
    const CELLS: [u16; 6] = [0x0203, 0x0204, 0x0205, 0x00FD, 0x027E, 0x00BD];
    let Ok(s) = xls::workbook(original) else {
        return false;
    };
    let Ok(globals) = xls::substream(&s, 0) else {
        return false;
    };
    globals.iter().filter(|x| x.id == 0x0085).any(|b| {
        let body = b.body(&s);
        let at = u32::from_le_bytes(body[..4].try_into().unwrap_or([0; 4])) as usize;
        let recs = xls::substream(&s, at).unwrap_or_default();
        let rows: Vec<u16> = recs
            .iter()
            .filter(|x| CELLS.contains(&x.id) && x.end >= x.start + 6)
            .map(|x| u16::from_le_bytes([s[x.start + 4], s[x.start + 5]]))
            .collect();
        rows.windows(2).any(|w| w[1] < w[0])
    })
}

/// The original's substreams under their names after `scope`'s renames, without the deleted
/// sheets.
fn renamed(mut ledger: BTreeMap<String, Recs>, scope: &EditScope) -> BTreeMap<String, Recs> {
    for step in &scope.steps {
        match step {
            Step::Edit(RefEdit::Rename { from, to }) => {
                if let Some(v) = ledger.remove(from) {
                    ledger.insert(to.clone(), v);
                }
            }
            Step::Edit(RefEdit::DeleteSheet { name }) => {
                ledger.remove(name);
            }
            _ => {}
        }
    }
    ledger
}

fn container(original: &[u8], out: &[u8], r: &mut BinReport) {
    let report = crate::cfb::validate(out);
    if !report.ok() {
        r.fail(format!("container: {:?}", report.issues));
    }
    let limits = crate::cfb::Limits::default();
    let (Ok(a), Ok(b)) = (
        crate::cfb::Compound::open(original, &limits),
        crate::cfb::Compound::open(out, &limits),
    ) else {
        r.fail("container: cannot open");
        return;
    };
    let paths = |c: &crate::cfb::Compound<'_>| -> BTreeSet<String> {
        c.entries().map(|e| e.path.clone()).collect()
    };
    if paths(&a) != paths(&b) {
        r.fail("container: the set of streams and storages changed");
    }
    for e in a.entries().filter(|e| {
        e.kind == crate::cfb::Kind::Stream && e.path.trim_start_matches('/') != "Workbook"
    }) {
        if a.stream(&e.path).ok() != b.stream(&e.path).ok() {
            r.fail(format!("container: stream {} changed", e.path));
        }
    }
}

/// Each BOUNDSHEET of `out` points at a sheet substream, and each INDEX offset at a DBCELL.
/// An INDEX entry the original already had wrong (same sheet, same entry) is not a finding:
/// a sheet the save does not rebuild keeps its INDEX as it was.
fn records(original: &[u8], out: &[u8], r: &mut BinReport) {
    let mut before = BTreeSet::new();
    // A damaged original is not the output's finding.
    let _ = index_errors(original, &mut |sheet, k, _| {
        before.insert((sheet.to_string(), k));
    });
    let missed = index_errors(out, &mut |sheet, k, why| {
        if !before.contains(&(sheet.to_string(), k)) {
            r.fail(why);
        }
    });
    if let Err(why) = missed {
        r.fail(why);
    }
}

/// Calls `found(sheet, entry, why)` for each INDEX offset of `s` that is not a DBCELL; an
/// error when a BOUNDSHEET points at no sheet substream.
fn index_errors(s: &[u8], found: &mut dyn FnMut(&str, usize, String)) -> Result<(), String> {
    let globals = xls::substream(s, 0).map_err(|e| format!("globals: {e}"))?;
    for b in globals.iter().filter(|x| x.id == 0x0085) {
        let body = b.body(s);
        let at = u32::from_le_bytes(body[..4].try_into().unwrap_or([0; 4])) as usize;
        let name = xls::sheet_name(body).unwrap_or_default();
        let recs = xls::substream(s, at).map_err(|e| format!("BOUNDSHEET at {at}: {e}"))?;
        for ix in recs.iter().filter(|x| x.id == 0x020B && x.depth == 1) {
            let chunks = ix.body(s).get(16..).unwrap_or(&[]).as_chunks::<4>().0;
            for (k, chunk) in chunks.iter().enumerate() {
                let p = u32::from_le_bytes(*chunk) as usize;
                if s.get(p..p + 2) != Some(&0x00D7u16.to_le_bytes()[..]) {
                    let why = format!("INDEX at {} points at {p}, not a DBCELL", ix.start);
                    found(&name, k, why);
                }
            }
        }
    }
    Ok(())
}

/// Records the save does not own, in stream order.
/// Opaque records, with the globals' FONT, FORMAT and XF records apart (by kind): a save may
/// append to those (new cell formats) but never change or drop one.
type Recs = Vec<(u16, Vec<u8>)>;
type Ledger = (BTreeMap<String, Recs>, BTreeMap<u16, Vec<Vec<u8>>>);

/// The opaque records per substream: `""` for the globals, then each sheet by name.
/// `structural` and `merges` add the records a structural or merge save owns.
fn opaque(s: &[u8], structural: bool, merges: bool) -> Result<Ledger, xls::XlsError> {
    let globals = xls::substream(s, 0)?;
    let mut parts = vec![(String::new(), globals.clone())];
    for (k, b) in globals.iter().filter(|x| x.id == 0x0085).enumerate() {
        let body = b.body(s);
        let at = u32::from_le_bytes(body[..4].try_into().unwrap_or([0; 4])) as usize;
        let name = xls::sheet_name(body).unwrap_or_else(|| format!("#{k}"));
        parts.push((name, xls::substream(s, at)?));
    }
    let mut out = BTreeMap::new();
    let mut styles: BTreeMap<u16, Vec<Vec<u8>>> = BTreeMap::new();
    for (key, recs) in parts {
        let list: &mut Recs = out.entry(key.clone()).or_default();
        let mut owned = false;
        let masked = if structural && !key.is_empty() {
            let mut m = drawing::masked(s, &recs);
            m.extend(gate_bin_refs::masked(s, &recs));
            m
        } else {
            BTreeMap::new()
        };
        for (i, x) in recs.into_iter().enumerate() {
            if key.is_empty() && matches!(x.id, 0x0031 | 0x041E | 0x00E0 | xls::XFCRC | xls::XFEXT)
            {
                styles.entry(x.id).or_default().push(x.body(s).to_vec());
                owned = false;
                continue;
            }
            if x.id != 0x003C {
                owned = xls::is_cell_table(x.id)
                    || matches!(
                        x.id,
                        0x020B
                            | 0x0200
                            | 0x00FC
                            | 0x00FF
                            | 0x0085
                            | 0x01C1
                            | 0x007D
                            | 0x023E
                            | 0x0041
                            | 0x001D
                    )
                    || (!key.is_empty() && matches!(x.id, 0x0225 | 0x0055 | 0x0099))
                    || (merges && x.id == 0x00E5)
                    || (structural && matches!(x.id, 0x0018 | 0x0017 | 0x01AE | 0x003D))
                    || (structural && gate_bin_refs::owns(&x, x.body(s)))
                    || (structural && x.depth <= 1 && gate_bin_pivots::owns(x.id, key.is_empty()));
            }
            if !owned {
                let body = masked.get(&i).cloned();
                list.push((x.id, body.unwrap_or_else(|| x.body(s).to_vec())));
            }
        }
    }
    Ok((out, styles))
}

/// Every kind of `after` starts with the records of that kind in `before`. XFCRC and XFExt
/// stay as they were while the XF records do, and are all dropped once XFs are appended.
fn appended_only(
    before: &BTreeMap<u16, Vec<Vec<u8>>>,
    after: &BTreeMap<u16, Vec<Vec<u8>>>,
) -> bool {
    let ext = [xls::XFCRC, xls::XFEXT];
    let grew = after.get(&0x00E0).map(Vec::len) != before.get(&0x00E0).map(Vec::len);
    let ext_ok = ext.iter().all(|id| match (before.get(id), after.get(id)) {
        (_, None) if grew => true,
        (b, a) if !grew => b == a,
        _ => false,
    });
    ext_ok
        && before
            .iter()
            .filter(|(id, _)| !ext.contains(id))
            .all(|(id, recs)| after.get(id).is_some_and(|a| a.starts_with(recs)))
}

fn round_trip(
    original_stream: &[u8],
    stream: &[u8],
    edited_xlsx: &[u8],
    out: &[u8],
    structural: bool,
    r: &mut BinReport,
) {
    let converted = match xls::convert(out) {
        Ok(c) => c.xlsx,
        Err(e) => return r.fail(format!("round trip: {e}")),
    };
    if structural {
        drawing::check_pictures(&converted, edited_xlsx, r);
    }
    if let Some(p) = xls::marks::round_trip(&converted, edited_xlsx, xls::marks::XLS) {
        r.fail(p);
    }
    let first = xls::xf_count(original_stream);
    for p in xls::check_styles(stream, first, edited_xlsx, &converted) {
        r.fail(p);
    }
    let (Ok(a), Ok(b)) = (
        Workbook::from_bytes(converted.clone()),
        Workbook::from_bytes(edited_xlsx.to_vec()),
    ) else {
        return r.fail("round trip: cannot read the packages");
    };
    if a.sheet_names() != b.sheet_names() {
        return r.fail("round trip: sheet names differ");
    }
    match (read_all(&converted), read_all(edited_xlsx)) {
        (Ok(pa), Ok(pb)) => match (model_xlsx::load(&pa), model_xlsx::load(&pb)) {
            (Ok(ma), Ok(mb)) => {
                if ma.defined_names != mb.defined_names {
                    r.fail(format!(
                        "round trip: defined names {:?} ≠ {:?}",
                        ma.defined_names, mb.defined_names
                    ));
                }
                for (sa, sb) in ma.sheets.iter().zip(&mb.sheets) {
                    if sa.merges != sb.merges {
                        r.fail(format!("round trip: {} merged ranges differ", sb.name));
                    }
                }
            }
            _ => r.fail("round trip: cannot model the packages"),
        },
        _ => r.fail("round trip: cannot read the packages"),
    }
    for (index, name) in b.sheet_names().iter().enumerate() {
        let part = b.sheets()[index].part.as_deref();
        let (la, lb) = (
            xls::layout_of_sheet(&converted, a.sheets()[index].part.as_deref()),
            xls::layout_of_sheet(edited_xlsx, part),
        );
        match xls::layout_diff(&la, &lb, xls::layout_out::Grid::Xls) {
            Ok(c) if c.is_empty() => {}
            Ok(c) => r.fail(format!(
                "round trip: {name} column widths or formats, row heights or formats, default sizes or frozen panes differ: {c:?}"
            )),
            Err(why) => r.fail(format!("round trip: {name}: {why}")),
        }
        let (Ok(sa), Ok(sb)) = (
            a.sheet(name, Formulas::Cached),
            b.sheet(name, Formulas::Cached),
        ) else {
            r.fail(format!("round trip: cannot read sheet {name}"));
            continue;
        };
        let mut keys: BTreeSet<(u32, u32)> = sa.cells().map(|c| (c.row, c.col)).collect();
        keys.extend(sb.cells().map(|c| (c.row, c.col)));
        for (row, col) in keys {
            let (ca, cb) = (sa.cell(row, col), sb.cell(row, col));
            let at = format!("{name}!{}", xls::a1(row, col));
            let blank = |c: &Option<crate::xlsx::read::Cell<'_>>| {
                c.as_ref()
                    .is_none_or(|c| c.value == Value::Empty && c.formula.is_none() && c.style == 0)
            };
            if blank(&ca) && blank(&cb) {
                continue;
            }
            let (Some(ca), Some(cb)) = (ca, cb) else {
                r.fail(format!("round trip: {at} present on one side only"));
                continue;
            };
            if ca.style != cb.style {
                r.fail(format!(
                    "round trip: {at} style {} ≠ {}",
                    ca.style, cb.style
                ));
            }
            match (&ca.formula, &cb.formula) {
                (None, None) => {
                    // A NaN number (a damaged cell) reads as NaN on both sides.
                    let nan = matches!((&ca.value, &cb.value),
                        (Value::Number(x), Value::Number(y)) if x.is_nan() && y.is_nan());
                    if ca.value != cb.value && !nan {
                        r.fail(format!(
                            "round trip: {at} value {:?} ≠ {:?}",
                            ca.value, cb.value
                        ));
                    }
                }
                (Some(fa), Some(fb)) => {
                    let (va, vb) = (xls::cached_of(&ca.value), xls::cached_of(&cb.value));
                    if !xls::same_cached(&va, &vb) {
                        r.fail(format!("round trip: {at} cached result {va:?} ≠ {vb:?}"));
                    }
                    let canon = xls::canonical_formula(stream, index, (row, col), fb);
                    if fa.as_ref() != fb.as_ref() && canon.as_deref() != Some(fa.as_ref()) {
                        r.fail(format!("round trip: {at} formula {fa} ≠ {fb}"));
                    }
                }
                _ => r.fail(format!("round trip: {at} formula present on one side only")),
            }
        }
    }
}

fn calamine_check(
    original: &[u8],
    edited_xlsx: &[u8],
    out: &[u8],
    scope: &EditScope,
    r: &mut BinReport,
) {
    let Ok(mut book) = Xls::new(Cursor::new(out.to_vec())) else {
        // Only a regression counts: a file calamine could not read before is not checked.
        if Xls::new(Cursor::new(original.to_vec())).is_ok() {
            r.fail("calamine cannot open the output");
        }
        return;
    };
    let Ok(twin) = Workbook::from_bytes(edited_xlsx.to_vec()) else {
        return;
    };
    for (name, cells) in &scope.cells {
        let (Ok(range), Ok(sheet)) = (
            book.worksheet_range(name),
            twin.sheet(name, Formulas::Cached),
        ) else {
            r.fail(format!("calamine cannot read sheet {name}"));
            continue;
        };
        for &(row, col) in cells {
            let Some(cell) = sheet.cell(row, col).filter(|c| c.formula.is_none()) else {
                continue;
            };
            let got = range.get_value((row, col));
            let same = match (cell.value, got) {
                (Value::Number(v), Some(d)) => calamine_number(d) == Some(v),
                (Value::DateTime(t), Some(d)) => calamine_number(d) == Some(t.serial),
                (Value::Text(s), Some(d)) => d.get_string() == Some(s),
                (Value::Bool(b), Some(Data::Bool(x))) => b == *x,
                (Value::Empty, None | Some(Data::Empty)) => true,
                (Value::Error(_), Some(Data::Error(_))) => true,
                _ => false,
            };
            if !same {
                r.fail(format!(
                    "calamine: {name}!{} reads {got:?}",
                    xls::a1(row, col)
                ));
            }
        }
    }
}

/// The number calamine read: a number cell under a date format reads as a date or date-time
/// (`DateTime`, or `DateTimeIso` from some readers), which counts as its serial.
pub(crate) fn calamine_number(d: &Data) -> Option<f64> {
    match d {
        Data::DateTime(t) => Some(t.as_f64()),
        Data::DateTimeIso(s) => crate::xlsx::cells::iso_date_serial(s).ok(),
        _ => d.as_f64(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_reads_as_its_serial_and_only_that() {
        use calamine::{ExcelDateTime, ExcelDateTimeType};
        let date = Data::DateTime(ExcelDateTime::new(
            46_000.5,
            ExcelDateTimeType::DateTime,
            false,
        ));
        assert_eq!(calamine_number(&date), Some(46_000.5));
        assert_ne!(calamine_number(&date), Some(46_001.5));
        let iso = Data::DateTimeIso("2025-12-09T12:00:00".into());
        assert_eq!(calamine_number(&iso), Some(46_000.5));
        assert_eq!(calamine_number(&Data::Float(2.0)), Some(2.0));
        assert_eq!(calamine_number(&Data::String("x".into())), None);
    }

    fn kinds(xfs: usize, ext: bool) -> BTreeMap<u16, Vec<Vec<u8>>> {
        let mut m = BTreeMap::new();
        m.insert(0x00E0, vec![vec![0u8; 20]; xfs]);
        if ext {
            m.insert(xls::XFCRC, vec![vec![1]]);
            m.insert(xls::XFEXT, vec![vec![2]]);
        }
        m
    }

    #[test]
    fn xfext_is_kept_with_the_same_xfs_and_dropped_once_they_grow() {
        assert!(appended_only(&kinds(16, true), &kinds(16, true)));
        assert!(!appended_only(&kinds(16, true), &kinds(16, false)));
        assert!(appended_only(&kinds(16, true), &kinds(17, false)));
        assert!(!appended_only(&kinds(16, true), &kinds(17, true)));
    }

    /// calamine 0.26 panics on some real files (a VBA module offset past its stream, BIN20):
    /// the gate turns that into a finding, or skips the check when the original panics too.
    #[test]
    fn a_calamine_panic_is_a_finding_only_when_the_original_reads() {
        let panics = |_: &mut BinReport| panic!("calamine panicked");
        let mut r = BinReport::default();
        guard_calamine(&mut r, || true, panics);
        assert_eq!(
            r.problems,
            ["calamine panicked reading the output: calamine panicked"]
        );
        let mut r = BinReport::default();
        guard_calamine(&mut r, || panic!("the original panics too"), panics);
        assert!(r.problems.is_empty());
        let mut r = BinReport::default();
        guard_calamine(&mut r, || true, |r| r.fail("calamine: A1 reads 2"));
        assert_eq!(r.problems, ["calamine: A1 reads 2"]);
    }

    /// A number under a date format reads back from calamine as a date: the same serial
    /// passes, a changed value is still a finding.
    #[test]
    fn calamine_reads_a_dated_number_as_its_serial_and_finds_a_changed_one() {
        use crate::xls::test_writer::{number, sheet, standard_globals, xls};
        // XF 17 has the built-in date format 14.
        let book = |v: f64| {
            xls(
                &standard_globals(),
                &[sheet("S", vec![number(0, 1, 17, v)])],
            )
        };
        let (original, same, changed) = (book(46_000.0), book(46_000.0), book(46_001.0));
        let twin = xls::convert(&same).expect("convert").xlsx;
        let mut scope = EditScope::default();
        scope.cells.insert("S".into(), BTreeSet::from([(0, 1)]));
        let mut r = BinReport::default();
        calamine_check(&original, &twin, &same, &scope, &mut r);
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        let mut r = BinReport::default();
        calamine_check(&original, &twin, &changed, &scope, &mut r);
        assert_eq!(r.problems.len(), 1, "{:?}", r.problems);
        assert!(
            r.problems[0].starts_with("calamine: S!B1 reads"),
            "{:?}",
            r.problems
        );
    }

    #[test]
    fn a_date_format_on_a_number_saves() {
        let ops: Vec<crate::xlsx::ops::Op> = serde_json::from_str(
            r#"[{"op":"set_cell_xf","sheet":"Data","cells":[{"ref":"A1","xf":17}]}]"#,
        )
        .unwrap();
        let book = crate::xls::test_writer::sample_book();
        let out = crate::edit::edit_xls_bytes(&book, &ops).expect("saved");
        let mut cal = Xls::new(Cursor::new(out.bytes)).unwrap();
        let got = cal
            .worksheet_range("Data")
            .unwrap()
            .get_value((0, 0))
            .cloned();
        assert!(
            matches!(got, Some(Data::DateTime(ref t)) if t.as_f64() == 7.0),
            "{got:?}"
        );
    }

    /// Cells out of row order (a chart's cached values after them) are told apart.
    #[test]
    fn cells_out_of_row_order_are_found() {
        use crate::xls::test_writer::{number, sheet, standard_globals, xls};
        let book = |rows: &[u16]| {
            let cells = rows.iter().map(|&r| number(r, 0, 15, 1.0)).collect();
            xls(&standard_globals(), &[sheet("S", cells)])
        };
        assert!(!unordered_cells(&book(&[0, 1, 4])));
        assert!(unordered_cells(&book(&[2, 5, 0])));
    }
}
