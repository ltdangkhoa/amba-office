//! Saving edits back into the original `.xls` (BIFF8), keeping everything else as it was.
//!
//! The edit itself runs on the converted xlsx twin with the usual ops and gate; this module
//! then writes the cells the edit scope declares back into the original `Workbook` stream:
//!
//! - **Owned records**, regenerated: the cell records of edited sheets (an edited cell inside a
//!   MULRK/MULBLANK splits that record into single cells), their ROW/DBCELL blocks, INDEX and
//!   DIMENSIONS; the SST (new strings are appended, existing entries keep their bytes and
//!   indexes) and EXTSST; the BOUNDSHEET stream offsets; new cell formats as FONT, FORMAT and
//!   XF records appended after the existing ones ([`super::styles_out`]); the cached result
//!   of every formula the recalculation changed, and RecalcId so Excel recalculates on load
//!   ([`super::recache`]).
//! - **Opaque records**, copied byte for byte in their original order: everything else,
//!   including untouched cells (formula tokens too), charts, drawings, notes, names, styles
//!   and records we do not know. Other compound-file streams (VBA, summary information,
//!   pivot caches) are copied unchanged.
//!
//! Structural steps (insert/delete rows or columns, sheet add/rename/delete/reorder) are
//! replayed on the records first ([`super::structure`]); merged ranges are rewritten from the
//! twin when the batch declares them.
//!
//! Refused with a stable code, leaving the file untouched: a structural step that would move
//! references we do not own → `xls_structure_unsupported`; other object edits (tables,
//! charts, page setup, ...) or a sort that conditional formats, validations or comments
//! would have to follow → `xls_edit_unsupported`; a cell style Excel 97-2003 cannot hold (a
//! gradient, more than 4050 formats) → `xls_style_unsupported`; a formula the compiler cannot
//! encode → `xls_formula_unsupported`; editing the anchor cell of a shared or array formula
//! → `xls_shared_formula_unsupported`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::biff_write::{self as bw, Cached, CellOut};
use super::globals::{self, Book, SheetKind};
use super::layout_out::{self as lo, Change};
use super::recache;
use super::structure;
use super::styles_out::{self, NewStyles};
use super::{compile, formula, XlsError};
use crate::xlsx::read::{Formulas, Value, Workbook};

/// Fresh formula results by sheet index ([`recache`]).
type Fresh = HashMap<usize, BTreeMap<(u16, u16), Cached>>;
use crate::xlsx::scope::{EditScope, Obj};

/// Why an edit cannot be saved as `.xls`. `code` is a stable key for localized messages.
#[derive(Debug, Clone, PartialEq)]
pub struct SaveError {
    /// `xls_structure_unsupported`, `xls_style_unsupported`, `gate_bin_rejected`, ...
    pub code: &'static str,
    /// What was refused, in English, for logs and the agent.
    pub reason: String,
}

impl SaveError {
    fn new(code: &'static str, reason: impl Into<String>) -> Self {
        Self {
            code,
            reason: reason.into(),
        }
    }
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.reason)
    }
}

impl std::error::Error for SaveError {}

impl From<XlsError> for SaveError {
    fn from(e: XlsError) -> Self {
        SaveError::new(e.code(), e.to_string())
    }
}

/// What a save re-encoded.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SaveReport {
    /// Cells written from the edit scope.
    pub cells_written: usize,
    /// Strings appended to the shared string table.
    pub strings_added: usize,
    /// Sheets whose cell table was regenerated; the others were copied.
    pub sheets_rebuilt: usize,
    /// Cell formats (XF records) appended for new styles.
    pub styles_added: usize,
    /// Formulas outside the edit whose cached result was refreshed from the recalculation.
    pub formulas_recached: usize,
    /// Structural steps replayed on the records (insert/delete rows or columns, sheets).
    pub structure_steps: usize,
}

/// The saved `.xls` file.
pub struct Saved {
    /// The compound file bytes.
    pub bytes: Vec<u8>,
    /// What was re-encoded.
    pub report: SaveReport,
}

const BOF: u16 = 0x0809;
const EOF: u16 = 0x000A;
const BOUNDSHEET: u16 = 0x0085;
const DEFCOLWIDTH: u16 = 0x0055;
const FONT: u16 = 0x0031;
const FORMAT: u16 = 0x041E;
const XF: u16 = 0x00E0;
/// XFCRC and XFExt ([MS-XLS] 2.4.354, 2.4.355): extended colours of existing XFs, valid only
/// while the CRC over the XF records matches; see [`write_globals`].
pub(crate) const XFCRC: u16 = 0x087C;
pub(crate) const XFEXT: u16 = 0x087D;
pub(super) const MULRK: u16 = 0x00BD;
const MERGEDCELLS: u16 = 0x00E5;
pub(super) const MULBLANK: u16 = 0x00BE;
/// Records that follow a FORMULA and belong to it; the last three mark a shared-formula anchor.
const FOLLOWERS: [u16; 5] = [bw::STRING, bw::CONTINUE, 0x04BC, 0x0221, 0x0236];
pub(super) const CELLS: [u16; 9] = [
    0x0203,
    0x027E,
    MULRK,
    bw::LABELSST,
    0x0204,
    0x00D6,
    0x0205,
    0x0201,
    MULBLANK,
];

/// Is `id` part of a sheet's cell table?
pub(crate) fn is_cell_table(id: u16) -> bool {
    CELLS.contains(&id)
        || FOLLOWERS.contains(&id)
        || matches!(id, bw::ROW | bw::DBCELL | bw::FORMULA)
}

/// Which of `recs` (id, depth) belong to the sheet's cell table. A CONTINUE belongs to the
/// record before it: a formula's string result, or a drawing's text (TXO) or a PLS record,
/// which are not part of the table.
pub(crate) fn cell_table_mask(recs: impl IntoIterator<Item = (u16, u32)>) -> Vec<bool> {
    let mut prev = false;
    recs.into_iter()
        .map(|(id, depth)| {
            if depth != 1 {
                return false;
            }
            if id != bw::CONTINUE {
                prev = is_cell_table(id);
            }
            prev
        })
        .collect()
}

/// One record in place: `start` is its header, `end` one past its body.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Raw {
    pub id: u16,
    pub start: usize,
    pub end: usize,
    /// 1 for the substream's own records, more inside an embedded substream (a chart).
    pub depth: u32,
}

impl Raw {
    pub fn body<'s>(&self, s: &'s [u8]) -> &'s [u8] {
        &s[self.start + 4..self.end]
    }
}

/// The records of the substream whose BOF is at `at`, through its EOF.
pub(crate) fn substream(s: &[u8], at: usize) -> Result<Vec<Raw>, XlsError> {
    let mut out = Vec::new();
    let mut depth = 0u32;
    let mut p = at;
    loop {
        let h = s
            .get(p..p + 4)
            .ok_or_else(|| XlsError::Corrupt(format!("substream at {at} has no EOF")))?;
        let id = u16::from_le_bytes([h[0], h[1]]);
        let end = p + 4 + u16::from_le_bytes([h[2], h[3]]) as usize;
        if end > s.len() {
            return Err(XlsError::Corrupt(format!(
                "record 0x{id:04X} runs past the end"
            )));
        }
        if out.is_empty() && id != BOF {
            return Err(XlsError::Corrupt(format!("no BOF at {at}")));
        }
        if id == BOF {
            depth += 1;
        }
        out.push(Raw {
            id,
            start: p,
            end,
            depth,
        });
        p = end;
        if id == EOF {
            depth -= 1;
            if depth == 0 {
                return Ok(out);
            }
        }
    }
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    b.get(i..i + 2)
        .map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4)
        .map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

fn put_u32(b: &mut [u8], i: usize, v: u32) {
    b[i..i + 4].copy_from_slice(&v.to_le_bytes());
}

/// The `Workbook` stream of a compound file.
pub(crate) fn workbook(bytes: &[u8]) -> Result<Vec<u8>, XlsError> {
    super::workbook_stream(bytes).map(|(s, _)| s)
}

/// `text` as the decoder prints it after compiling it for `base` on sheet `sheet`, or `None`
/// when it does not compile. The gate compares written formulas in this form.
pub(crate) fn canonical_formula(
    stream: &[u8],
    sheet: usize,
    base: (u32, u32),
    text: &str,
) -> Option<String> {
    let book = globals::read(stream).ok()?;
    let names: Vec<String> = book.sheets.iter().map(|s| s.name.clone()).collect();
    let rgce = compile::compile(
        text,
        &compile::Ctx {
            book: &book,
            sheet_names: &names,
            sheet,
            biff: compile::Biff::V8,
        },
    )
    .ok()?;
    let ctx = formula::Ctx {
        book: &book,
        sheet_names: &names,
        base: (base.0, base.1 as u16),
    };
    formula::decode(&rgce, &[], &ctx).ok()
}

pub(super) type Edits = BTreeMap<(u16, u16), Option<(u16, CellOut)>>;

/// Writes the cells `scope` declares, taken from `edited_xlsx`, back into `original`, with
/// the column widths, row heights and frozen panes that changed.
pub fn save(original: &[u8], edited_xlsx: &[u8], scope: &EditScope) -> Result<Saved, SaveError> {
    let base = super::convert(original)?.xlsx;
    save_with_base(original, &base, edited_xlsx, scope)
}

/// [`save`] given `base`, the twin `original` converts to (the edit started from it).
pub(crate) fn save_with_base(
    original: &[u8],
    base: &[u8],
    edited_xlsx: &[u8],
    scope: &EditScope,
) -> Result<Saved, SaveError> {
    if !scope.steps.is_empty() || !scope.new_sheets.is_empty() || scope.sheets_moved {
        return save_structure(original, edited_xlsx, scope);
    }
    refuse_out_of_scope(scope)?;
    super::marks::refuse_changes(
        base,
        edited_xlsx,
        super::marks::XLS,
        "xls_edit_unsupported",
        ".xls",
    )?;
    let stream = workbook(original)?;
    let book = globals::read(&stream)?;
    let names: Vec<String> = book.sheets.iter().map(|s| s.name.clone()).collect();
    refuse_unowned(&stream, &book, scope)?;
    let twin = Workbook::from_bytes(edited_xlsx.to_vec())
        .map_err(|e| SaveError::new("xls_corrupt", e.to_string()))?;
    let mut strings = Strings::new(&book);
    let mut edits: HashMap<usize, Edits> = HashMap::new();
    let mut report = SaveReport::default();
    let layout = layout_changes(&book, &twin, base, edited_xlsx, scope)?;
    let styles = new_styles(&book, &twin, edited_xlsx, scope, &layout)?;
    let xf_count = book.xfs.len().max(1) + styles.xfs.len();
    report.styles_added = styles.xfs.len();
    for (sheet_name, cells) in &scope.cells {
        if cells.is_empty() {
            continue;
        }
        let index = names.iter().position(|n| n == sheet_name).ok_or_else(|| {
            SaveError::new(
                "xls_structure_unsupported",
                format!("no sheet `{sheet_name}` in the .xls"),
            )
        })?;
        if book.sheets[index].kind != SheetKind::Worksheet {
            return Err(SaveError::new(
                "xls_edit_unsupported",
                format!("`{sheet_name}` is not a worksheet"),
            ));
        }
        let sheet = twin
            .sheet(sheet_name, Formulas::Cached)
            .map_err(|e| SaveError::new("xls_corrupt", e.to_string()))?;
        let ctx = compile::Ctx {
            book: &book,
            sheet_names: &names,
            sheet: index,
            biff: compile::Biff::V8,
        };
        let entry = edits.entry(index).or_default();
        for &(row, col) in cells {
            if row > 65535 || col > 255 {
                return Err(SaveError::new(
                    "xls_edit_unsupported",
                    "the cell is beyond IV65536, the Excel 97-2003 grid",
                ));
            }
            let out = match sheet.cell(row, col) {
                None => None,
                Some(cell) => cell_out(&cell, xf_count, &ctx, &mut strings)?,
            };
            entry.insert((row as u16, col as u16), out);
            report.cells_written += 1;
        }
    }
    report.strings_added = strings.added.len();
    let mut fresh: Fresh = HashMap::new();
    for (name, cells) in recache::fresh(&twin) {
        if let Some(i) = names.iter().position(|n| *n == name) {
            fresh.insert(i, cells);
        }
    }
    let new_stream = rebuild(
        &stream,
        &edits,
        &fresh,
        &layout,
        &strings,
        &styles,
        &mut report,
    )?;
    let file = crate::cfb::Compound::open(original, &crate::cfb::Limits::default())
        .map_err(|e| SaveError::new("xls_corrupt", e.to_string()))?;
    let mut writer = crate::cfb::Writer::copy_of(&file)
        .map_err(|e| SaveError::new("xls_corrupt", e.to_string()))?;
    writer.replace("Workbook", new_stream);
    let bytes = writer
        .finish()
        .map_err(|e| SaveError::new("xls_corrupt", e.to_string()))?;
    Ok(Saved { bytes, report })
}

/// [`save_with_base`] for a batch with structural steps: the steps are replayed on the
/// records first ([`structure::apply`]), then the declared cells are written on top, from the
/// replayed file and its own converted twin. Cells of a new sheet all count as declared.
fn save_structure(
    original: &[u8],
    edited_xlsx: &[u8],
    scope: &EditScope,
) -> Result<Saved, SaveError> {
    let twin = Workbook::from_bytes(edited_xlsx.to_vec())
        .map_err(|e| SaveError::new("xls_corrupt", e.to_string()))?;
    let final_names = twin.sheet_names();
    let stream = workbook(original)?;
    let replayed = structure::apply(&stream, scope, &final_names)?;
    let file = crate::cfb::Compound::open(original, &crate::cfb::Limits::default())
        .map_err(|e| SaveError::new("xls_corrupt", e.to_string()))?;
    let mut writer = crate::cfb::Writer::copy_of(&file)
        .map_err(|e| SaveError::new("xls_corrupt", e.to_string()))?;
    writer.replace("Workbook", replayed);
    let moved = writer
        .finish()
        .map_err(|e| SaveError::new("xls_corrupt", e.to_string()))?;
    let base = super::convert(&moved)?.xlsx;
    let mut rest = scope.clone();
    rest.steps.clear();
    rest.new_sheets.clear();
    rest.sheets_moved = false;
    for name in &scope.new_sheets {
        if let Ok(sheet) = twin.sheet(name, Formulas::Cached) {
            for c in sheet.cells() {
                rest.cell(name, c.row, c.col);
            }
        }
    }
    let mut saved = save_with_base(&moved, &base, edited_xlsx, &rest)?;
    saved.report.structure_steps = scope.steps.len() + usize::from(scope.sheets_moved);
    Ok(saved)
}

/// What changed in each worksheet's layout (column and row sizes and formats, default
/// sizes, frozen panes, merged ranges), by sheet index.
fn layout_changes(
    book: &Book,
    twin: &Workbook,
    base: &[u8],
    edited_xlsx: &[u8],
    scope: &EditScope,
) -> Result<HashMap<usize, Change>, SaveError> {
    let mut layout: HashMap<usize, Change> = HashMap::new();
    for (i, entry) in twin.sheets().iter().enumerate() {
        if book
            .sheets
            .get(i)
            .is_none_or(|s| s.kind != SheetKind::Worksheet)
        {
            continue;
        }
        let part = entry.part.as_deref();
        let mut change = lo::diff(
            &lo::of_sheet(base, part),
            &lo::of_sheet(edited_xlsx, part),
            lo::Grid::Xls,
        )
        .map_err(|why| SaveError::new("xls_edit_unsupported", why))?;
        if scope.objects.contains(&(entry.name.clone(), Obj::Merges)) {
            let after = lo::merges_of(twin, &entry.name);
            let base_book = Workbook::from_bytes(base.to_vec())
                .map_err(|e| SaveError::new("xls_corrupt", e.to_string()))?;
            if lo::merges_of(&base_book, &entry.name) != after {
                change.merges = Some(after);
            }
        }
        if !change.is_empty() {
            layout.insert(i, change);
        }
    }
    Ok(layout)
}

/// The twin's cell formats past the original XF count that edited cells and changed column
/// and row formats use (and those between, so the indexes stay the same), as records to
/// append.
fn new_styles(
    book: &Book,
    twin: &Workbook,
    edited_xlsx: &[u8],
    scope: &EditScope,
    layout: &HashMap<usize, Change>,
) -> Result<NewStyles, SaveError> {
    let mut upto = 0usize;
    for change in layout.values() {
        let cols = change.cols.iter().flat_map(|c| c.values().map(|c| c.style));
        let rows = change.rows.values().filter_map(|r| r.and_then(|r| r.style));
        if let Some(m) = cols.chain(rows).map(|s| s as usize + 1).max() {
            upto = upto.max(m);
        }
    }
    for (name, cells) in &scope.cells {
        let Ok(sheet) = twin.sheet(name, Formulas::Cached) else {
            continue;
        };
        for &(row, col) in cells {
            if let Some(c) = sheet.cell(row, col) {
                upto = upto.max(c.style as usize + 1);
            }
        }
    }
    if upto <= book.xfs.len() {
        return Ok(NewStyles::default());
    }
    let table =
        crate::xlsx::style_table::StyleTable::from_xlsx(edited_xlsx, crate::numfmt::Locale::EnUs)
            .map_err(|e| SaveError::new("xls_corrupt", e))?;
    styles_out::plan(book, &table, upto)
}

fn refuse_out_of_scope(scope: &EditScope) -> Result<(), SaveError> {
    let layout = |o: &Obj| {
        matches!(
            o,
            Obj::ColWidths
                | Obj::AxisFormats
                | Obj::FreezePane
                | Obj::Merges
                | Obj::CondFormats
                | Obj::Validations
                | Obj::Comments
        )
    };
    if let Some((sheet, obj)) = scope.objects.iter().find(|(_, o)| !layout(o)) {
        return Err(SaveError::new(
            "xls_edit_unsupported",
            format!("{obj:?} on `{sheet}` is not saved to .xls yet"),
        ));
    }
    if !scope.names.is_empty() || scope.pivot_caches {
        return Err(SaveError::new(
            "xls_edit_unsupported",
            "defined names and pivot caches are not saved to .xls yet",
        ));
    }
    Ok(())
}

/// A batch may declare conditional formats, validations or comments (a sort does) only on a
/// sheet that has none: the `.xls` keeps those records opaque, so they could not follow.
fn refuse_unowned(stream: &[u8], book: &Book, scope: &EditScope) -> Result<(), SaveError> {
    for (name, obj) in &scope.objects {
        let ids: &[u16] = match obj {
            Obj::CondFormats => &[0x01B0, 0x01B1, 0x0879, 0x087A],
            Obj::Validations => &[0x01B2, 0x01BE],
            Obj::Comments => &[0x001C],
            _ => continue,
        };
        let Some(sheet) = book.sheets.iter().find(|s| &s.name == name) else {
            continue;
        };
        if substream(stream, sheet.offset)?
            .iter()
            .any(|r| r.depth == 1 && ids.contains(&r.id))
        {
            return Err(SaveError::new(
                "xls_edit_unsupported",
                format!("{obj:?} on `{name}` cannot follow this edit in .xls yet"),
            ));
        }
    }
    Ok(())
}

/// Shared strings: the original table plus strings appended by this save.
pub(crate) struct Strings {
    index: HashMap<String, u32>,
    next: u32,
    pub added: Vec<String>,
}

impl Strings {
    fn new(book: &Book) -> Self {
        let mut index = HashMap::new();
        for (i, s) in book.sst.iter().enumerate() {
            if s.runs.is_empty() {
                index.entry(s.text.clone()).or_insert(i as u32);
            }
        }
        Self {
            index,
            next: book.sst.len() as u32,
            added: Vec::new(),
        }
    }

    fn get(&mut self, s: &str) -> u32 {
        if let Some(&i) = self.index.get(s) {
            return i;
        }
        let i = self.next;
        self.next += 1;
        self.index.insert(s.to_string(), i);
        self.added.push(s.to_string());
        i
    }
}

fn cell_out(
    cell: &crate::xlsx::read::Cell<'_>,
    xf_count: usize,
    ctx: &compile::Ctx,
    strings: &mut Strings,
) -> Result<Option<(u16, CellOut)>, SaveError> {
    if cell.style as usize >= xf_count {
        return Err(SaveError::new(
            "xls_style_unsupported",
            "the cell's format is missing from the saved formats",
        ));
    }
    let xf = cell.style as u16;
    if let Some(f) = &cell.formula {
        let rgce = compile::compile(f, ctx)
            .map_err(|why| SaveError::new("xls_formula_unsupported", why))?;
        let cached = recache::cached_of(&cell.value);
        return Ok(Some((xf, CellOut::Formula(rgce, cached))));
    }
    let out = match cell.value {
        Value::Number(v) => CellOut::Number(v),
        Value::DateTime(d) => CellOut::Number(d.serial),
        Value::Text(s) => CellOut::Sst(strings.get(s)),
        Value::Bool(b) => CellOut::Bool(b),
        Value::Error(e) => CellOut::Error(formula::error_code(e)),
        Value::Empty if xf == 0 => return Ok(None),
        Value::Empty => CellOut::Blank,
    };
    Ok(Some((xf, out)))
}

fn rebuild(
    stream: &[u8],
    edits: &HashMap<usize, Edits>,
    fresh: &Fresh,
    layout: &HashMap<usize, Change>,
    strings: &Strings,
    styles: &NewStyles,
    report: &mut SaveReport,
) -> Result<Vec<u8>, SaveError> {
    let globals = substream(stream, 0)?;
    // Sheet BOF offsets in BOUNDSHEET order.
    let offsets: Vec<usize> = globals
        .iter()
        .filter(|r| r.id == BOUNDSHEET)
        .map(|r| u32_at(r.body(stream), 0) as usize)
        .collect();
    let mut out = write_globals(stream, &globals, strings, styles)?;
    let mut order: Vec<usize> = (0..offsets.len()).collect();
    order.sort_by_key(|&i| offsets[i]);
    let mut moved: HashMap<usize, usize> = HashMap::new();
    let mut cursor = globals.last().map_or(0, |r| r.end);
    for i in order {
        let at = offsets[i];
        if moved.contains_key(&at) {
            continue;
        }
        if at < cursor {
            return Err(SaveError::new(
                "xls_corrupt",
                "sheets overlap in the Workbook stream",
            ));
        }
        let recs = substream(stream, at)?;
        out.extend_from_slice(&stream[cursor..at]);
        let new_start = out.len();
        moved.insert(at, new_start);
        let none = Edits::new();
        let e = edits.get(&i).unwrap_or(&none);
        let mut stale = fresh
            .get(&i)
            .map(|f| recache::stale(stream, &recs, f))
            .unwrap_or_default();
        stale.retain(|k, _| !e.contains_key(k));
        let no_change = Change::default();
        let sizes = layout.get(&i).unwrap_or(&no_change);
        if e.is_empty() && stale.is_empty() && sizes.is_empty() {
            out.extend(shifted_copy(stream, &recs, new_start as i64 - at as i64));
        } else {
            out.extend(rebuild_sheet(stream, &recs, e, &stale, sizes, new_start)?);
            report.sheets_rebuilt += 1;
            report.formulas_recached += stale.len();
        }
        cursor = recs.last().map_or(at, |r| r.end);
    }
    out.extend_from_slice(&stream[cursor.min(stream.len())..]);
    let bounds: Vec<usize> = substream(&out, 0)?
        .iter()
        .filter(|r| r.id == BOUNDSHEET)
        .map(|r| r.start + 4)
        .collect();
    for (at, old) in bounds.into_iter().zip(offsets) {
        if let Some(&new) = moved.get(&old) {
            put_u32(&mut out, at, new as u32);
        }
    }
    if report.cells_written > 0 || report.formulas_recached > 0 {
        let globals = substream(&out, 0)?;
        recache::force_recalc(&mut out, &globals);
    }
    Ok(out)
}

/// The globals substream, with `strings` appended to the SST and the EXTSST regenerated, and
/// `styles` appended after the last FONT, FORMAT and XF records.
///
/// Appending XFs invalidates XFCRC (its `cxfs` and `crc` cover the XF records), and Excel
/// then ignores every XFExt. Rather than leave a check that silently fails, the save drops
/// XFCRC and all XFExt records together: every cell shows the palette colour its XF already
/// holds, as Excel 97-2003 and our reader do, and the file stays self-consistent.
fn write_globals(
    stream: &[u8],
    globals: &[Raw],
    strings: &Strings,
    styles: &NewStyles,
) -> Result<Vec<u8>, SaveError> {
    let mut out = Vec::with_capacity(globals.last().map_or(0, |r| r.end) + 1024);
    if strings.added.is_empty() && styles.is_empty() {
        out.extend_from_slice(&stream[..globals.last().map_or(0, |r| r.end)]);
        return Ok(out);
    }
    let last = |id: u16| globals.iter().rposition(|r| r.id == id);
    let after_font = last(FONT);
    let after_format = last(FORMAT).or(after_font);
    let after_xf = last(XF);
    if !styles.is_empty() && (after_font.is_none() || after_xf.is_none()) {
        return Err(SaveError::new(
            "xls_style_unsupported",
            "the .xls has no font or cell format records to extend",
        ));
    }
    let append = |out: &mut Vec<u8>, i: usize| {
        for (at, id, bodies) in [
            (after_font, FONT, &styles.fonts),
            (after_format, FORMAT, &styles.formats),
            (after_xf, XF, &styles.xfs),
        ] {
            if at == Some(i) {
                for b in bodies {
                    out.extend(bw::rec(id, b));
                }
            }
        }
    };
    let dropped = |id: u16| !styles.is_empty() && matches!(id, XFCRC | XFEXT);
    if strings.added.is_empty() {
        for (i, r) in globals.iter().enumerate() {
            if dropped(r.id) {
                continue;
            }
            out.extend_from_slice(&stream[r.start..r.end]);
            append(&mut out, i);
        }
        return Ok(out);
    }
    let added = strings.added.len() as u32;
    let total = strings.next;
    let mut run: Option<(usize, usize)> = None;
    let mut ext_at: Option<usize> = None;
    let mut i = 0;
    while i < globals.len() {
        let r = globals[i];
        if r.id == bw::SST {
            let start = out.len();
            let mut first = stream[r.start..r.end].to_vec();
            let cst_total = u32_at(&first, 4).saturating_add(added);
            put_u32(&mut first, 4, cst_total);
            put_u32(&mut first, 8, total);
            out.extend(first);
            while globals.get(i + 1).is_some_and(|n| n.id == bw::CONTINUE) {
                i += 1;
                out.extend_from_slice(&stream[globals[i].start..globals[i].end]);
            }
            out.extend(bw::sst_continues(&strings.added));
            run = Some((start, out.len()));
        } else if r.id == bw::EXTSST {
            ext_at = Some(out.len());
            out.extend(vec![0; bw::extsst_len(total as usize)]);
        } else if r.id == EOF && run.is_none() {
            let start = out.len();
            let head = [added.to_le_bytes(), total.to_le_bytes()].concat();
            out.extend(bw::rec(bw::SST, &head));
            out.extend(bw::sst_continues(&strings.added));
            run = Some((start, out.len()));
            ext_at = Some(out.len());
            out.extend(vec![0; bw::extsst_len(total as usize)]);
            out.extend_from_slice(&stream[r.start..r.end]);
        } else if !dropped(r.id) {
            out.extend_from_slice(&stream[r.start..r.end]);
            append(&mut out, i);
        }
        i += 1;
    }
    if let (Some((a, b)), Some(at)) = (run, ext_at) {
        let positions = bw::sst_positions(&out, a, b)
            .ok_or_else(|| SaveError::new("xls_corrupt", "the shared string table is damaged"))?;
        let ext = bw::extsst(&positions);
        out[at..at + ext.len()].copy_from_slice(&ext);
    }
    Ok(out)
}

/// An untouched sheet moved by `delta` bytes: only INDEX holds absolute offsets.
pub(super) fn shifted_copy(stream: &[u8], recs: &[Raw], delta: i64) -> Vec<u8> {
    let base = recs[0].start;
    let mut out = stream[base..recs.last().map_or(base, |r| r.end)].to_vec();
    if delta == 0 {
        return out;
    }
    for r in recs.iter().filter(|r| r.id == bw::INDEX && r.depth == 1) {
        let body = r.start + 4 - base;
        let mut at = body + 12;
        while at + 4 <= r.end - base {
            let v = u32_at(&out, at);
            if v != 0 {
                put_u32(&mut out, at, (v as i64 + delta) as u32);
            }
            at += 4;
        }
    }
    out
}

/// A cell-table entry: its record bytes (with any followers) and its last column.
struct Entry {
    last: u16,
    bytes: Vec<u8>,
    anchor: bool,
}

pub(super) fn rebuild_sheet(
    stream: &[u8],
    recs: &[Raw],
    edits: &Edits,
    stale: &BTreeMap<(u16, u16), Cached>,
    sizes: &Change,
    start: usize,
) -> Result<Vec<u8>, SaveError> {
    let mask = cell_table_mask(recs.iter().map(|r| (r.id, r.depth)));
    let table: Vec<usize> = (0..recs.len()).filter(|&i| mask[i]).collect();
    let (first, last) = match (table.first(), table.last()) {
        (Some(&a), Some(&b)) => (a, b),
        _ => {
            let at = recs
                .iter()
                .position(|r| r.id == bw::DIMENSIONS)
                .map_or(recs.len() - 1, |i| i + 1);
            (at, at - 1)
        }
    };
    // Other records between the table's records (drawings, notes, ...) keep their order and
    // follow the rebuilt table; those whose fields the save rewrites before the table cannot.
    let displaced: Vec<Raw> = (first..=last)
        .filter(|&i| !mask[i])
        .map(|i| recs[i])
        .collect();
    if let Some(r) = displaced.iter().find(|r| {
        r.depth == 1 && matches!(r.id, bw::INDEX | bw::DIMENSIONS | lo::COLINFO | DEFCOLWIDTH)
    }) {
        return Err(SaveError::new(
            "xls_edit_unsupported",
            format!(
                "the sheet's cell table is interleaved with record 0x{:04X}",
                r.id
            ),
        ));
    }
    let mut rows: BTreeMap<u16, Vec<u8>> = BTreeMap::new();
    let mut cells: BTreeMap<(u16, u16), Entry> = BTreeMap::new();
    let mut had_dbcell = false;
    let mut prev: Option<(u16, u16)> = None;
    let region: &[Raw] = if last + 1 > first {
        &recs[first..=last]
    } else {
        &[]
    };
    for (r, _) in region.iter().zip(&mask[first..]).filter(|(_, &m)| m) {
        let body = r.body(stream);
        let bytes = &stream[r.start..r.end];
        match r.id {
            bw::ROW => {
                rows.insert(u16_at(body, 0), bytes.to_vec());
            }
            bw::DBCELL => had_dbcell = true,
            id if FOLLOWERS.contains(&id) => {
                let e = prev.and_then(|k| cells.get_mut(&k)).ok_or_else(|| {
                    SaveError::new(
                        "xls_corrupt",
                        format!("record 0x{id:04X} without its formula"),
                    )
                })?;
                e.bytes.extend_from_slice(bytes);
                e.anchor |= matches!(id, 0x04BC | 0x0221 | 0x0236);
            }
            id => {
                let (row, col) = (u16_at(body, 0), u16_at(body, 2));
                let last_col = if matches!(id, MULRK | MULBLANK) {
                    u16_at(body, body.len().saturating_sub(2))
                } else {
                    col
                };
                cells.insert(
                    (row, col),
                    Entry {
                        last: last_col.max(col),
                        bytes: bytes.to_vec(),
                        anchor: false,
                    },
                );
                prev = Some((row, col));
            }
        }
    }
    let had_rows = !rows.is_empty();
    let mut touched_rows = BTreeSet::new();
    for (&(row, col), new) in edits {
        let covering = cells
            .range(..=(row, col))
            .next_back()
            .filter(|(&(r, _), e)| r == row && e.last >= col)
            .map(|(&k, _)| k);
        if let Some(key) = covering {
            if cells[&key].last > key.1 {
                let e = cells.remove(&key).unwrap_or(Entry {
                    last: 0,
                    bytes: Vec::new(),
                    anchor: false,
                });
                for (c, single) in split_multi(&e.bytes) {
                    cells.insert(
                        (row, c),
                        Entry {
                            last: c,
                            bytes: single,
                            anchor: false,
                        },
                    );
                }
            }
            if cells.get(&(row, col)).is_some_and(|e| e.anchor) {
                return Err(SaveError::new(
                    "xls_shared_formula_unsupported",
                    "this cell holds a shared or array formula used by other cells",
                ));
            }
            cells.remove(&(row, col));
        }
        if let Some((xf, value)) = new {
            cells.insert(
                (row, col),
                Entry {
                    last: col,
                    bytes: bw::cell(row, col, *xf, value),
                    anchor: false,
                },
            );
        }
        touched_rows.insert(row);
    }
    for (key, cached) in stale {
        if let Some(e) = cells.get_mut(key) {
            e.bytes = recache::recached(&e.bytes, cached);
        }
    }
    let old_default = recs
        .iter()
        .find(|r| r.id == lo::DEFAULTROWHEIGHT && r.depth == 1 && r.end - r.start >= 8)
        .map_or(0x00FF, |r| u16_at(r.body(stream), 2));
    let new_default = sizes.default_height.flatten().map(lo::twips);
    let default_height = new_default.unwrap_or(old_default);
    if let Some(h) = new_default {
        // Rows with an automatic height follow the new default.
        for raw in rows.values_mut() {
            *raw = lo::row_to_default(raw, h);
        }
    }
    for (&row, &size) in &sizes.rows {
        let row = u16::try_from(row).map_err(|_| {
            SaveError::new(
                "xls_edit_unsupported",
                "a row past 65536, beyond the Excel 97-2003 grid",
            )
        })?;
        let raw = match rows.get(&row) {
            Some(raw) => raw.clone(),
            None => {
                let mic = cells
                    .range((row, 0)..=(row, u16::MAX))
                    .next()
                    .map_or(0, |(&(_, c), _)| c);
                let mac = cells
                    .range((row, 0)..=(row, u16::MAX))
                    .next_back()
                    .map_or(0, |(_, e)| e.last + 1);
                bw::row(row, mic, mac, default_height)
            }
        };
        rows.insert(row, lo::resized_row(&raw, size, default_height));
    }
    for row in touched_rows {
        let mut in_row = cells.range((row, 0)..=(row, u16::MAX));
        let mic = in_row.next().map(|(&(_, c), _)| c);
        let mac = cells
            .range((row, 0)..=(row, u16::MAX))
            .next_back()
            .map(|(_, e)| e.last + 1);
        let (mic, mac) = (mic.unwrap_or(0), mac.unwrap_or(0));
        match rows.get_mut(&row) {
            Some(raw) => *raw = bw::row_with_cols(raw, mic, mac),
            None if had_rows && mac > 0 => {
                rows.insert(row, bw::row(row, mic, mac, default_height));
            }
            None => {}
        }
    }
    let mut all_rows: BTreeSet<u16> = rows.keys().copied().collect();
    all_rows.extend(cells.keys().map(|&(r, _)| r));
    let mut groups: BTreeMap<u16, Vec<u16>> = BTreeMap::new();
    for r in all_rows {
        groups.entry(r / 32).or_default().push(r);
    }
    let blocks = if had_dbcell { groups.len() } else { 0 };
    let range = {
        let r1 = cells.keys().next().map(|&(r, _)| r);
        let r2 = cells.keys().next_back().map(|&(r, _)| r);
        let c1 = cells.keys().map(|&(_, c)| c).min();
        let c2 = cells.values().map(|e| e.last).max();
        match (r1, r2, c1, c2) {
            (Some(a), Some(b), Some(c), Some(d)) => Some((a as u32, b as u32, c, d)),
            _ => None,
        }
    };

    let mut body = stream[recs[0].start..recs[0].end].to_vec();
    let mut index_slot: Option<(usize, u32)> = None;
    let mut ib_xf: Option<u32> = None;
    let mut new_cols = sizes.cols.as_ref().map(|cols| {
        let bodies: Vec<&[u8]> = recs
            .iter()
            .filter(|r| r.id == lo::COLINFO && r.depth == 1)
            .map(|r| r.body(stream))
            .collect();
        lo::colinfos(cols, &lo::col_flags(&bodies))
    });
    // Default sizes: records to write in place, or before the first record that follows
    // them when the sheet has none.
    let mut new_row_default = sizes.default_height.map(|h| {
        let old = recs
            .iter()
            .find(|r| r.id == lo::DEFAULTROWHEIGHT && r.depth == 1)
            .map(|r| r.body(stream));
        lo::default_row_height(old, h)
    });
    let width = sizes.default_width;
    let mut new_defcol = width
        .flatten()
        .map(|w| bw::rec(DEFCOLWIDTH, &lo::base_width(w).to_le_bytes()));
    let mut new_std = width.map(|w| {
        w.map(|w| bw::rec(lo::STANDARDWIDTH, &lo::width_256(w).to_le_bytes()))
            .unwrap_or_default()
    });
    let has = |id: u16| recs[1..first].iter().any(|r| r.id == id && r.depth == 1);
    for r in &recs[1..first] {
        let bytes = &stream[r.start..r.end];
        if r.depth == 1 {
            // Missing records go in the order of [MS-XLS] 2.1.7.20.5: DEFAULTROWHEIGHT
            // before WSBOOL, DEFCOLWIDTH before COLINFO, STANDARDWIDTH before DIMENSIONS.
            let before_row_default = matches!(
                r.id,
                0x0081 | DEFCOLWIDTH | lo::COLINFO | lo::STANDARDWIDTH | bw::DIMENSIONS
            );
            if before_row_default && !has(lo::DEFAULTROWHEIGHT) {
                body.extend(new_row_default.take().unwrap_or_default());
            }
            let before_defcol = matches!(r.id, lo::COLINFO | lo::STANDARDWIDTH | bw::DIMENSIONS);
            if before_defcol && !has(DEFCOLWIDTH) {
                if let Some(rec) = new_defcol.take() {
                    ib_xf = Some((start + body.len()) as u32);
                    body.extend(rec);
                }
            }
        }
        match (r.id, r.depth) {
            (lo::DEFAULTROWHEIGHT, 1) if new_row_default.is_some() => {
                body.extend(new_row_default.take().unwrap_or_default());
            }
            (lo::STANDARDWIDTH, 1) if width.is_some() => {
                body.extend(new_std.take().unwrap_or_default());
            }
            (lo::COLINFO, 1) if sizes.cols.is_some() => {
                body.extend(new_cols.take().unwrap_or_default());
            }
            (bw::DIMENSIONS, 1) => {
                body.extend(new_cols.take().unwrap_or_default());
                body.extend(new_std.take().unwrap_or_default());
                body.extend(bw::dimensions(range));
            }
            (bw::INDEX, 1) => {
                index_slot = Some((body.len(), u32_at(r.body(stream), 12)));
                body.extend(vec![0; 20 + 4 * blocks]);
            }
            (DEFCOLWIDTH, 1) => {
                ib_xf = Some((start + body.len()) as u32);
                match new_defcol.take() {
                    Some(rec) => body.extend(rec),
                    None => body.extend_from_slice(bytes),
                }
            }
            _ => body.extend_from_slice(bytes),
        }
    }
    // A sheet with none of the records they precede gets them before its cell table.
    body.extend(new_row_default.take().unwrap_or_default());
    if let Some(rec) = new_defcol.take() {
        ib_xf = Some((start + body.len()) as u32);
        body.extend(rec);
    }
    body.extend(new_std.take().unwrap_or_default());
    let mut dbcells = Vec::new();
    for rows_in in groups.values() {
        let block_start = body.len();
        let mut first_row = None;
        for r in rows_in {
            if let Some(raw) = rows.get(r) {
                first_row.get_or_insert(body.len());
                body.extend_from_slice(raw);
            }
        }
        let mut offsets = Vec::new();
        let mut prev_pos = first_row.unwrap_or(block_start) + 20;
        for &r in rows_in {
            let at = body.len();
            let mut any = false;
            for (_, e) in cells.range((r, 0)..=(r, u16::MAX)) {
                body.extend_from_slice(&e.bytes);
                any = true;
            }
            if any {
                offsets.push(u16::try_from(at.saturating_sub(prev_pos)).unwrap_or(u16::MAX));
                prev_pos = at;
            } else {
                offsets.push(0);
            }
        }
        if had_dbcell {
            let at = body.len();
            let back = (at - first_row.unwrap_or(block_start)) as u32;
            dbcells.push((start + at) as u32);
            body.extend(bw::dbcell(back, &offsets));
        }
    }
    body.extend(new_cols.take().unwrap_or_default());
    let mut new_pane = None;
    let mut saw_window2 = false;
    let mut merges = sizes.merges.as_deref().map(lo::merged_cells);
    let mut after_window = false;
    for r in displaced.iter().chain(&recs[last + 1..]) {
        let bytes = &stream[r.start..r.end];
        if width.is_some() && r.id == lo::STANDARDWIDTH && r.depth == 1 {
            continue; // written before DIMENSIONS
        }
        if sizes.merges.is_some() && r.depth == 1 {
            if r.id == MERGEDCELLS {
                body.extend(merges.take().unwrap_or_default());
                continue;
            }
            if r.id == EOF || (after_window && !lo::in_window_group(r.id)) {
                body.extend(merges.take().unwrap_or_default());
            }
            after_window |= lo::in_window_group(r.id);
        }
        let Some(frozen) = sizes.frozen.filter(|_| r.depth == 1) else {
            body.extend_from_slice(bytes);
            continue;
        };
        if new_pane.is_some() && !lo::before_pane(r.id) {
            body.extend(new_pane.take().unwrap_or_default());
        }
        match r.id {
            lo::WINDOW2 => {
                body.extend(lo::window2(bytes, frozen));
                new_pane = frozen.map(lo::pane);
                saw_window2 = true;
            }
            lo::PANE | lo::SELECTION => {}
            EOF if !saw_window2 && frozen.is_some() => {
                // A sheet without WINDOW2 (written by other tools) gets Excel's default one.
                body.extend(lo::window2(&lo::default_window2(), frozen));
                body.extend(frozen.map(lo::pane).unwrap_or_default());
                body.extend_from_slice(bytes);
            }
            _ => body.extend_from_slice(bytes),
        }
    }
    if let Some((at, old_xf)) = index_slot {
        let rw_mic = range.map_or(0, |r| r.0);
        let rw_mac = range.map_or(0, |r| r.1 + 1);
        let rec = bw::index(rw_mic, rw_mac, ib_xf.unwrap_or(old_xf), &dbcells);
        body[at..at + rec.len()].copy_from_slice(&rec);
    }
    Ok(body)
}

/// Single RK/BLANK records for each column of a MULRK/MULBLANK.
pub(super) fn split_multi(bytes: &[u8]) -> Vec<(u16, Vec<u8>)> {
    let id = u16_at(bytes, 0);
    let body = &bytes[4.min(bytes.len())..];
    let (row, first) = (u16_at(body, 0), u16_at(body, 2));
    let item = if id == MULRK { 6 } else { 2 };
    let n = body.len().saturating_sub(6) / item;
    (0..n)
        .map(|k| {
            let at = 4 + k * item;
            let col = first + k as u16;
            let mut b = [row.to_le_bytes(), col.to_le_bytes()].concat();
            b.extend_from_slice(&body[at..at + item]);
            (col, bw::rec(if id == MULRK { 0x027E } else { 0x0201 }, &b))
        })
        .collect()
}
