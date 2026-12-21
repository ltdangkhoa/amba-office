//! Saving edits back into the original `.xlsb`, keeping everything else as it was.
//!
//! The edit runs on the converted xlsx twin with the usual ops and gate; this module then
//! writes the cells the edit scope declares back into the package:
//!
//! - **Dirty parts**, re-encoded record by record: the worksheets with edited cells,
//!   resized rows or columns, a changed frozen pane, or formulas whose cached result the
//!   recalculation changed ([`super::sheet_out`]); the shared strings (new strings are
//!   appended, existing items keep their bytes and indexes); the styles (new formats
//!   appended, [`super::styles_out`]). Inside a dirty part every record the save does not
//!   own is copied byte for byte in its original order.
//! - **Every other part** (workbook, relationships, comments, drawings, VBA, ...) is copied
//!   raw, compressed bytes included.
//!
//! - **Hyperlinks** the edit added, changed or removed: their BrtHLink records and the
//!   sheet's relationships ([`super::links_out`]).
//! - **Notes** the edit added, changed or removed: the comments part, the VML drawing and,
//!   for a sheet's first note, its relationships and content types ([`super::notes_out`]).
//!
//! Structural steps (insert/delete rows or columns, sheet add/rename/delete/reorder) are
//! replayed on the records first ([`super::structure`]); merged cells are rewritten in the
//! sheet's BrtBeginMergeCells block.
//!
//! Refused with a stable code, leaving the file untouched: a structural step that would
//! have to move content we do not own → `xlsb_structure_unsupported`; other object edits
//! (tables, charts, names, ...) → `xlsb_edit_unsupported`; a gradient
//! fill → `xlsb_style_unsupported`; a formula the compiler cannot encode →
//! `xlsb_formula_unsupported`; the anchor of a shared formula or a cell of an array formula
//! → `xlsb_shared_formula_unsupported`.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write;

use crate::verifier::package::rels_path;

use super::convert::{self, Package, MAX_PART_BYTES};
use super::links_out;
use super::notes_out;
use super::objects_out;
use super::records::{self, put_record, rt};
use super::sheet_out::{self, Edits, Out, SheetEdit};
use super::styles_out;
use crate::xls::compile::{self, Biff};
use crate::xls::globals::Book;
use crate::xls::layout_out::{self as lo, Change};
use crate::xls::{SaveError, SaveReport, Saved};
use crate::xlsx::read::{Formulas, Value, Workbook};
use crate::xlsx::scope::{EditScope, Obj};

const MAX_ROW: u32 = 1_048_575;
const MAX_COL: u32 = 16_383;

fn fail(code: &'static str, reason: impl Into<String>) -> SaveError {
    SaveError {
        code,
        reason: reason.into(),
    }
}

impl From<super::XlsbError> for SaveError {
    fn from(e: super::XlsbError) -> Self {
        fail(e.code(), e.to_string())
    }
}

/// Writes the cells `scope` declares, taken from `edited_xlsx`, back into `original`, with
/// the column widths, row heights and frozen panes that changed.
pub fn save(original: &[u8], edited_xlsx: &[u8], scope: &EditScope) -> Result<Saved, SaveError> {
    let base = super::convert(original)?.xlsx;
    save_with_base(original, &base, edited_xlsx, scope)
}

/// `formula` compiled for sheet `sheet` of the `.xlsb` whose workbook part is `book`.
pub(crate) fn compile_for(
    book: &Book,
    names: &[String],
    sheet: usize,
    formula: &str,
) -> Result<Vec<u8>, String> {
    compile::compile(
        formula,
        &compile::Ctx {
            book,
            sheet_names: names,
            sheet,
            biff: Biff::V12,
        },
    )
}

/// Whether the batch has structural steps (rows, columns or sheets).
pub(crate) fn is_structural(scope: &EditScope) -> bool {
    !scope.steps.is_empty() || !scope.new_sheets.is_empty() || scope.sheets_moved
}

/// Object edits `.xlsb` does not save yet.
fn refuse_objects(scope: &EditScope) -> Result<(), SaveError> {
    if let Some((sheet, obj)) = scope.objects.iter().find(|(_, o)| {
        !matches!(
            o,
            Obj::ColWidths | Obj::AxisFormats | Obj::FreezePane | Obj::Merges | Obj::Comments
        )
    }) {
        return Err(fail(
            "xlsb_edit_unsupported",
            format!("{obj:?} on `{sheet}` is not saved to .xlsb yet"),
        ));
    }
    if !scope.names.is_empty() || scope.pivot_caches {
        return Err(fail(
            "xlsb_edit_unsupported",
            "defined names and pivot caches are not saved to .xlsb yet",
        ));
    }
    Ok(())
}

/// Shared strings: the original table plus strings appended by this save.
struct Strings {
    index: HashMap<String, u32>,
    next: u32,
    added: Vec<String>,
    /// No shared string part: new text is written inline.
    inline: bool,
}

impl Strings {
    fn out(&mut self, s: &str) -> Out {
        if self.inline {
            return Out::Text(s.to_string());
        }
        if let Some(&i) = self.index.get(s) {
            return Out::Sst(i);
        }
        let i = self.next;
        self.next += 1;
        self.index.insert(s.to_string(), i);
        self.added.push(s.to_string());
        Out::Sst(i)
    }
}

/// [`save`] given `base`, the twin `original` converts to (the edit started from it).
pub(crate) fn save_with_base(
    original: &[u8],
    base: &[u8],
    edited_xlsx: &[u8],
    scope: &EditScope,
) -> Result<Saved, SaveError> {
    if is_structural(scope) {
        return save_structure(original, edited_xlsx, scope);
    }
    save_cells(original, base, edited_xlsx, scope, true)
}

/// The hyperlinks of sheet `name` in `twin` when they differ from those in `base`.
fn changed_links(
    base: &mut crate::xlsx::Workbook,
    twin: &mut crate::xlsx::Workbook,
    name: &str,
) -> Result<Option<Vec<crate::xlsx::notes::CellLink>>, SaveError> {
    let read = |wb: &mut crate::xlsx::Workbook| {
        let part = wb.sheet_part(name)?;
        wb.read_notes(&part).map(|n| n.links)
    };
    let (a, b) = (
        read(base).map_err(|e| fail("xlsb_corrupt", e))?,
        read(twin).map_err(|e| fail("xlsb_corrupt", e))?,
    );
    Ok((links_out::keys(&a) != links_out::keys(&b)).then_some(b))
}

/// The cells whose note differs between `base` and `twin` on sheet `name`, and the twin's
/// notes; `None` when they are the same.
fn changed_notes(
    base: &mut crate::xlsx::Workbook,
    twin: &mut crate::xlsx::Workbook,
    name: &str,
) -> Result<Option<notes_out::Change>, SaveError> {
    let read = |wb: &mut crate::xlsx::Workbook| {
        let part = wb.sheet_part(name)?;
        wb.read_legacy_notes(&part)
            .map(|n| notes_out::keys(&n.comments))
    };
    let (a, b) = (
        read(base).map_err(|e| fail("xlsb_corrupt", e))?,
        read(twin).map_err(|e| fail("xlsb_corrupt", e))?,
    );
    let cells = notes_out::changed_cells(&a, &b);
    Ok((!cells.is_empty()).then_some((cells, b)))
}

/// [`save_with_base`] without structural steps; `links` saves hyperlink edits too.
fn save_cells(
    original: &[u8],
    base: &[u8],
    edited_xlsx: &[u8],
    scope: &EditScope,
    links: bool,
) -> Result<Saved, SaveError> {
    refuse_objects(scope)?;
    crate::xls::marks::refuse_changes(
        base,
        edited_xlsx,
        crate::xls::marks::XLSB,
        "xlsb_edit_unsupported",
        ".xlsb",
    )?;
    let parts = convert::parts(original)?;
    let (book, names) = convert::formula_book(&parts.book)?;
    let twin = Workbook::from_bytes(edited_xlsx.to_vec())
        .map_err(|e| fail("xlsb_corrupt", e.to_string()))?;
    let base_book =
        Workbook::from_bytes(base.to_vec()).map_err(|e| fail("xlsb_corrupt", e.to_string()))?;
    let mut pkg = Package::open(original)?;
    let read = |pkg: &mut Package, name: &str| -> Result<Vec<u8>, SaveError> {
        pkg.part(name, MAX_PART_BYTES)?
            .ok_or_else(|| fail("xlsb_corrupt", format!("{name} is missing")))
    };
    let sst_bytes = match &parts.sst {
        Some(p) => Some(read(&mut pkg, p)?),
        None => None,
    };
    let mut strings = Strings {
        index: HashMap::new(),
        next: 0,
        added: Vec::new(),
        inline: sst_bytes.is_none(),
    };
    if let Some(data) = &sst_bytes {
        let sst = convert::shared_strings(data)?;
        strings.next = sst.len() as u32;
        for (i, s) in sst.iter().enumerate() {
            if s.runs.is_empty() {
                strings.index.entry(s.text.clone()).or_insert(i as u32);
            }
        }
    }
    let styles_bytes = match &parts.styles {
        Some(p) => Some(read(&mut pkg, p)?),
        None => None,
    };
    let xf_count = match &styles_bytes {
        Some(s) => styles_out::cell_xf_count(s)?,
        None => 0,
    };
    let mut report = SaveReport::default();
    let mut edits: HashMap<usize, Edits> = HashMap::new();
    let mut upto = 0usize;
    for (sheet_name, cells) in &scope.cells {
        if cells.is_empty() {
            continue;
        }
        let index = names.iter().position(|n| n == sheet_name).ok_or_else(|| {
            fail(
                "xlsb_structure_unsupported",
                format!("no sheet `{sheet_name}` in the .xlsb"),
            )
        })?;
        if parts.sheets[index].1.is_none() {
            return Err(fail(
                "xlsb_edit_unsupported",
                format!("`{sheet_name}` is not a worksheet"),
            ));
        }
        let sheet = twin
            .sheet(sheet_name, Formulas::Cached)
            .map_err(|e| fail("xlsb_corrupt", e.to_string()))?;
        let entry = edits.entry(index).or_default();
        for &(row, col) in cells {
            if row > MAX_ROW || col > MAX_COL {
                return Err(fail(
                    "xlsb_edit_unsupported",
                    "the cell is beyond the Excel grid",
                ));
            }
            let out = match sheet.cell(row, col) {
                None => None,
                Some(cell) => {
                    upto = upto.max(cell.style as usize + 1);
                    let xf = cell.style;
                    let value = if let Some(f) = &cell.formula {
                        let rgce = compile_for(&book, &names, index, f)
                            .map_err(|why| fail("xlsb_formula_unsupported", why))?;
                        Out::Formula(rgce, crate::xls::cached_of(&cell.value))
                    } else {
                        match cell.value {
                            Value::Number(v) => Out::Number(v),
                            Value::DateTime(d) => Out::Number(d.serial),
                            Value::Text(s) => strings.out(s),
                            Value::Bool(b) => Out::Bool(b),
                            Value::Error(e) => Out::Error(crate::xls::formula::error_code(e)),
                            Value::Empty if xf == 0 => {
                                entry.insert((row, col), None);
                                report.cells_written += 1;
                                continue;
                            }
                            Value::Empty => Out::Blank,
                        }
                    };
                    Some((xf, value))
                }
            };
            entry.insert((row, col), out);
            report.cells_written += 1;
        }
    }
    let mut dirty: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut added: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let open =
        |b: &[u8]| crate::xlsx::Workbook::open(b.to_vec()).map_err(|e| fail("xlsb_corrupt", e));
    let (mut base_wb, mut twin_wb) = (open(base)?, open(edited_xlsx)?);
    let mut names_in_zip: Option<Vec<String>> = None;
    let mut new_types = Vec::new();
    let mut thread_parts = super::threads::Pending::default();
    // Column and row sizes, formats and default sizes, by sheet index.
    let mut layouts: Vec<Option<Change>> = Vec::new();
    for entry in twin.sheets() {
        let twin_part = entry.part.as_deref();
        let change = lo::diff(
            &lo::of_sheet(base, twin_part),
            &lo::of_sheet(edited_xlsx, twin_part),
            lo::Grid::Xlsb,
        )
        .map_err(|why| fail("xlsb_edit_unsupported", why))?;
        let cols = change.cols.iter().flat_map(|c| c.values().map(|c| c.style));
        let rows = change.rows.values().filter_map(|r| r.and_then(|r| r.style));
        if let Some(m) = cols.chain(rows).map(|s| s as usize + 1).max() {
            upto = upto.max(m);
        }
        layouts.push(Some(change));
    }
    if upto > xf_count {
        let Some(styles) = &styles_bytes else {
            return Err(fail(
                "xlsb_style_unsupported",
                "the .xlsb has no styles part",
            ));
        };
        let table = crate::xlsx::style_table::StyleTable::from_xlsx(
            edited_xlsx,
            crate::numfmt::Locale::EnUs,
        )
        .map_err(|e| fail("xlsb_corrupt", e))?;
        if let Some(new) = styles_out::plan(styles, &table, xf_count, upto)? {
            report.styles_added = upto - xf_count;
            dirty.insert(parts.styles.clone().unwrap_or_default(), new);
        }
    }
    let fresh = crate::xls::recache::fresh(&twin);
    for (i, entry) in twin.sheets().iter().enumerate() {
        let Some(Some(part)) = parts.sheets.get(i).map(|s| s.1.clone()) else {
            continue;
        };
        let name = &entry.name;
        let mut change = layouts
            .get_mut(i)
            .and_then(Option::take)
            .unwrap_or_default();
        let merges = lo::merges_of(&twin, name);
        if lo::merges_of(&base_book, name) != merges {
            if !scope.objects.contains(&(name.clone(), Obj::Merges)) {
                return Err(fail(
                    "xlsb_edit_unsupported",
                    format!("merged cells on `{name}` changed outside the edit"),
                ));
            }
            change.merges = Some(merges);
        }
        let none = Edits::new();
        let e = SheetEdit {
            edits: edits.get(&i).unwrap_or(&none),
            fresh: fresh.get(name),
            change: &change,
        };
        let want = match links {
            true => changed_links(&mut base_wb, &mut twin_wb, name)?,
            false => None,
        };
        let notes = changed_notes(&mut base_wb, &mut twin_wb, name)?;
        let threads = super::threads::changed(&mut base_wb, &mut twin_wb, name)?;
        if notes.is_some() || threads.is_some() {
            if !scope.objects.contains(&(name.clone(), Obj::Comments)) {
                return Err(fail(
                    "xlsb_edit_unsupported",
                    format!("notes on `{name}` changed outside the edit"),
                ));
            }
            if let Some(why) = super::threads::unread(&mut pkg, &part, &mut base_wb, name)? {
                return Err(fail("xlsb_edit_unsupported", why));
            }
        }
        if e.edits.is_empty()
            && e.fresh.is_none()
            && change_is_empty(&change)
            && want.is_none()
            && notes.is_none()
            && threads.is_none()
        {
            continue;
        }
        let mut data = read(&mut pkg, &part)?;
        let mut rebuilt = false;
        if let Some((bytes, recached)) = sheet_out::rebuild(&data, &e)? {
            report.formulas_recached += recached;
            (data, rebuilt) = (bytes, true);
        }
        if let Some(want) = want {
            let rels = pkg.rels(&part)?;
            let rels_part = rels_path(&part);
            let rels_xml = pkg.part(&rels_part, MAX_PART_BYTES)?;
            if let Some((bytes, new_rels)) =
                links_out::rewrite(&data, &rels, rels_xml.as_deref(), &want)?
            {
                (data, rebuilt) = (bytes, true);
                match (new_rels, rels_xml.is_some()) {
                    (Some(r), true) => dirty.insert(rels_part, r),
                    (Some(r), false) => added.insert(rels_part, r),
                    (None, _) => None,
                };
            }
        }
        if let Some((cells, keys)) = notes {
            let rels_part = rels_path(&part);
            let rels_xml = match dirty.get(&rels_part).or(added.get(&rels_part)) {
                Some(r) => Some(r.clone()),
                None => pkg.part(&rels_part, MAX_PART_BYTES)?,
            };
            if names_in_zip.is_none() {
                names_in_zip = Some(zip_names(original)?);
            }
            let zipped = names_in_zip.clone().unwrap_or_default();
            let taken_now: Vec<String> = added.keys().cloned().collect();
            let taken = |n: &str| zipped.iter().chain(&taken_now).any(|t| t == n);
            let len = data.len();
            let changed = notes_out::save_sheet(
                &mut pkg,
                &part,
                &mut data,
                rels_xml.as_deref(),
                &taken,
                &cells,
                &keys,
            )?;
            rebuilt |= data.len() != len;
            dirty.extend(changed.dirty);
            added.extend(changed.added);
            if let Some(r) = changed.rels {
                match zipped.contains(&rels_part) {
                    true => dirty.insert(rels_part, r),
                    false => added.insert(rels_part, r),
                };
            }
            new_types.extend(changed.types);
        }
        if let Some(want) = threads {
            let rels_part = rels_path(&part);
            let rels_xml = match dirty.get(&rels_part).or(added.get(&rels_part)) {
                Some(r) => Some(r.clone()),
                None => pkg.part(&rels_part, MAX_PART_BYTES)?,
            };
            let zipped = match &names_in_zip {
                Some(z) => z.clone(),
                None => zip_names(original)?,
            };
            names_in_zip = Some(zipped.clone());
            let taken_now: Vec<String> = added.keys().cloned().collect();
            let taken = |n: &str| zipped.iter().chain(&taken_now).any(|t| t == n);
            let changed =
                super::threads::save_sheet(&mut pkg, &part, rels_xml.as_deref(), &taken, want)?;
            thread_parts.absorb(changed, &rels_part, &zipped, &mut dirty, &mut added);
        }
        if rebuilt {
            report.sheets_rebuilt += 1;
            dirty.insert(part, data);
        }
    }
    if !strings.added.is_empty() {
        let (Some(part), Some(data)) = (&parts.sst, &sst_bytes) else {
            return Err(fail("xlsb_corrupt", "the shared strings part is missing"));
        };
        report.strings_added = strings.added.len();
        dirty.insert(part.clone(), appended_strings(data, &strings.added)?);
    }
    if let Some(want) = super::threads::changed_persons(&mut base_wb, &mut twin_wb)? {
        if !scope.objects.iter().any(|(_, o)| *o == Obj::Comments) {
            return Err(fail(
                "xlsb_edit_unsupported",
                "the persons changed outside the edit",
            ));
        }
        let zipped = match names_in_zip {
            Some(z) => z,
            None => zip_names(original)?,
        };
        let taken_now: Vec<String> = added.keys().cloned().collect();
        let taken = |n: &str| zipped.iter().chain(&taken_now).any(|t| t == n);
        if base_wb
            .persons_raw()
            .map_err(|e| fail("xlsb_corrupt", e))?
            .is_none()
            && super::threads::book_persons(&mut pkg)?.1.is_some()
        {
            return Err(fail(
                "xlsb_edit_unsupported",
                "the persons list of the threaded comments cannot be read; editing notes is not saved to .xlsb",
            ));
        }
        let changed = super::threads::save_persons(&mut pkg, &taken, want)?;
        let (book, _) = super::threads::book_persons(&mut pkg)?;
        thread_parts.absorb(changed, &rels_path(&book), &zipped, &mut dirty, &mut added);
    }
    new_types.append(&mut thread_parts.types);
    let mut removed = drop_indexes(&mut pkg, &parts.sheets, &mut dirty)?;
    removed.extend(thread_parts.removed.iter().cloned());
    if !new_types.is_empty() || !removed.is_empty() {
        let types = read(&mut pkg, "[Content_Types].xml")?;
        let types = String::from_utf8(types)
            .map_err(|_| fail("xlsb_corrupt", "the content types are not UTF-8"))?;
        let mut types = notes_out::with_types(&types, &new_types)?;
        for index in &removed {
            types = objects_out::without_index_type(&types, index);
        }
        types = super::threads::without_types(&types, &thread_parts.untyped);
        dirty.insert("[Content_Types].xml".into(), types.into_bytes());
    }
    let bytes = repack_with(original, &dirty, &removed, &added)?;
    Ok(Saved { bytes, report })
}

/// The binary index of each sheet part in `dirty` ([MS-XLSB] 2.1.7.10) holds stream
/// offsets of the old records: its relationship goes from `dirty` and its part name is
/// returned for removal. Excel rebuilds the index.
fn drop_indexes(
    pkg: &mut Package,
    sheets: &[(String, Option<String>)],
    dirty: &mut BTreeMap<String, Vec<u8>>,
) -> Result<BTreeSet<String>, SaveError> {
    let mut removed = BTreeSet::new();
    for part in sheets.iter().filter_map(|s| s.1.as_ref()) {
        if !dirty.contains_key(part) {
            continue;
        }
        let rels = pkg.rels(part)?;
        let Some(index) = rels.iter().find(|r| objects_out::is_index_type(&r.1)) else {
            continue;
        };
        let rels_part = rels_path(part);
        let xml = match dirty.get(&rels_part) {
            Some(r) => Some(r.clone()),
            None => pkg.part(&rels_part, MAX_PART_BYTES)?,
        };
        let text = xml.map(|x| String::from_utf8_lossy(&x).into_owned());
        if let Some(r) = text.as_deref().and_then(objects_out::without_index_rel) {
            dirty.insert(rels_part, r.into_bytes());
        }
        removed.insert(index.2.clone());
    }
    Ok(removed)
}

/// [`save_with_base`] for a batch with structural steps: the steps are replayed on the
/// records first ([`super::structure::apply`]), then the declared cells are written on top,
/// from the replayed file and its own converted twin. Cells of a new sheet all count as
/// declared.
fn save_structure(
    original: &[u8],
    edited_xlsx: &[u8],
    scope: &EditScope,
) -> Result<Saved, SaveError> {
    refuse_objects(scope)?;
    let twin = Workbook::from_bytes(edited_xlsx.to_vec())
        .map_err(|e| fail("xlsb_corrupt", e.to_string()))?;
    let moved = super::structure::apply(original, scope, &twin.sheet_names())?;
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
    let mut saved = save_cells(&moved, &base, edited_xlsx, &rest, false)?;
    saved.report.structure_steps = scope.steps.len() + usize::from(scope.sheets_moved);
    Ok(saved)
}

fn change_is_empty(c: &Change) -> bool {
    c.is_empty()
}

/// The shared string part with `added` appended and its counts raised.
fn appended_strings(data: &[u8], added: &[String]) -> Result<Vec<u8>, SaveError> {
    let mut out = Vec::with_capacity(data.len() + added.len() * 16);
    for r in records::all(data)? {
        let body = &data[r.body.clone()];
        match r.rt {
            rt::BEGIN_SST if body.len() >= 8 => {
                let mut b = body.to_vec();
                for at in [0usize, 4] {
                    let n = u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
                    let n = n.saturating_add(added.len() as u32);
                    b[at..at + 4].copy_from_slice(&n.to_le_bytes());
                }
                put_record(&mut out, rt::BEGIN_SST, &b);
                continue;
            }
            rt::END_SST => {
                for s in added {
                    let mut b = vec![0u8];
                    let units: Vec<u16> = s.encode_utf16().collect();
                    b.extend((units.len() as u32).to_le_bytes());
                    b.extend(units.iter().flat_map(|u| u.to_le_bytes()));
                    put_record(&mut out, rt::SST_ITEM, &b);
                }
            }
            _ => {}
        }
        out.extend_from_slice(&data[r.header.start..r.body.end]);
    }
    Ok(out)
}

/// The package with the `dirty` parts replaced (deflated), the `removed` entries left out,
/// the `added` parts appended and every other entry copied raw.
pub(super) fn repack_with(
    original: &[u8],
    dirty: &BTreeMap<String, Vec<u8>>,
    removed: &BTreeSet<String>,
    added: &BTreeMap<String, Vec<u8>>,
) -> Result<Vec<u8>, SaveError> {
    let zerr = |e: zip::result::ZipError| fail("xlsb_corrupt", e.to_string());
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(original)).map_err(zerr)?;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::with_capacity(original.len())));
    let opts = crate::zip_write::options(zip::CompressionMethod::Deflated);
    for i in 0..zip.len() {
        let name = zip
            .by_index_raw(i)
            .map_err(zerr)?
            .name()
            .map_err(zerr)?
            .to_string();
        if removed.contains(&name) {
            continue;
        }
        match dirty.get(&name) {
            Some(bytes) => {
                w.start_file(name, opts).map_err(zerr)?;
                w.write_all(bytes)
                    .map_err(|e| fail("xlsb_corrupt", e.to_string()))?;
            }
            None => {
                let file = zip.by_index_raw(i).map_err(zerr)?;
                w.raw_copy_file(file).map_err(zerr)?;
            }
        }
    }
    for (name, bytes) in added {
        w.start_file(name.as_str(), opts).map_err(zerr)?;
        w.write_all(bytes)
            .map_err(|e| fail("xlsb_corrupt", e.to_string()))?;
    }
    let out = w.finish().map_err(zerr)?.into_inner();
    Ok(out)
}

/// The entry names of a package.
fn zip_names(bytes: &[u8]) -> Result<Vec<String>, SaveError> {
    let zip = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| fail("xlsb_corrupt", e.to_string()))?;
    zip.file_names()
        .map(|n| {
            n.map(String::from)
                .map_err(|e| fail("xlsb_corrupt", e.to_string()))
        })
        .collect()
}

/// Every entry of a package by name, uncompressed (for the gate).
pub(crate) fn entries(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    use crate::zip_limits::{self, Limits};
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    zip_limits::check_archive(&mut zip, &Limits::DEFAULT)?;
    let mut inflated = 0;
    let mut out = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        let mut file = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = file.name().map_err(|e| e.to_string())?.to_string();
        let data = zip_limits::read_entry_limited(&mut file, &Limits::DEFAULT, &mut inflated)?;
        out.push((name, data));
    }
    Ok(out)
}
