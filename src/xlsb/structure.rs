//! Structural edits on the original `.xlsb` package: insert and delete rows and columns, add,
//! rename, delete and reorder sheets (BIN15). [`apply`] replays the edit scope's steps on the
//! BIFF12 records, so the converted result matches the xlsx twin after the same steps; the
//! cell save ([`super::save`]) then writes the cells the batch declared on top.
//!
//! Owned here, besides the records [`super::save`] owns:
//! - on the edited sheet: row headers, cells (moved, or dropped when deleted; short cells are
//!   written in their long form), BrtWsDim, BrtColInfo, BrtMergeCell and array formula
//!   ranges, and the ranges of hyperlinks, the autofilter, conditional formats and data
//!   validations ([`super::ranges`]; a link whose cells are all deleted goes), and the
//!   sheet's notes: comment anchors and VML note boxes ([`super::notes_out`]; a note whose
//!   cell is deleted goes); shared formulas are unshared into their cells first, since
//!   their offsets differ per cell after an edit;
//! - formula tokens everywhere ([`crate::xls::shift`], the same shifter as `.xls`): cells
//!   and names that refer to the edited sheet, by 2D reference on that sheet or by 3D
//!   reference from anywhere;
//! - the workbook part's BrtBundleSh (name, order), BrtExternSheet sheet indexes, sheet-level
//!   BrtName indexes and BrtBookView's active and first tab; the workbook relationships and
//!   `[Content_Types].xml` for added and deleted sheets. The calculation chain
//!   (`calcChain.bin`) lists formula cells by position, so a structural save drops it and
//!   Excel rebuilds it.
//!
//! A 3D reference goes through an external-sheet entry, so renaming or reordering sheets
//! never touches formula tokens, and deleting a sheet turns references to it into `#REF!`
//! by marking its entries deleted.
//!
//! Refused with `xlsb_structure_unsupported` and the reason, leaving the file untouched,
//! when the edit would have to move references we do not own (the `refs_unknown` rule): a
//! row or column edit on a sheet with threaded comments, pictures, tables or any record we do not
//! know, or one that a chart's ranges use; one that renumbers a filter's columns, deletes
//! every cell of a filter, conditional format or validation, or moves cells that a rule
//! or validation formula refers to; deleting a sheet with its own defined names or related parts; pivot tables
//! anywhere; data tables (`ptgTbl`).

use std::collections::{BTreeMap, BTreeSet};

use crate::verifier::refs::{self, RefEdit};

use super::convert::{Package, MAX_PART_BYTES};
use super::notes_out;
use super::objects_out;
use super::ranges;
use super::records::{self, put_record, rt, Rd};
use crate::xls::compile::Biff;
use crate::xls::globals::SupBook;
use crate::xls::shift::{self, Axis, Edit, Scope};
use crate::xls::SaveError;
use crate::xlsx::scope::{EditScope, Step};

const HLINK: u16 = rt::HLINK;
const COND_FORMATS: u16 = ranges::COND_FORMATS;
/// The last record of the conditional format family (rules, scales, bars, icons).
const CF_LAST: u16 = 0x01D8;
const VALIDATIONS: u16 = 0x023D;
const DVALS_END: u16 = 0x023E;
const DVAL: u16 = ranges::DVAL;
const PROTECTION: u16 = 0x0217;
/// BrtBeginFilterColumn; the filter family runs from BrtBeginAFilter to BrtAFilterDateGroupItem.
const FILTER_COLUMN: u16 = 0x00A3;
const FILTERS_LAST: u16 = 0x00AF;
const DRAWING: u16 = 0x0226;
const LEGACY_DRAWING: u16 = 0x0227;
const AUTO_FILTER: u16 = 0x00A1;
const LIST_PARTS: u16 = 0x0294;
const AC_BEGIN: u16 = 0x0025;
const AC_END: u16 = 0x0026;
/// BrtRwDescent (in a row's AC block), BrtWsFmtInfoEx14 and BrtUid: no cell references.
const NO_REFS: [u16; 3] = [0x0400, 0x0415, 0x0C00];
/// BrtCellMeta ([MS-XLSB]): the metadata index of the cell record that follows it
/// (a dynamic array); no reference, it goes where its cell goes.
pub(super) const CELL_META: u16 = 0x0031;
/// BrtPhoneticInfo ([MS-XLSB]): the sheet's phonetic font, type and alignment; written by
/// Excel as those 10 bytes, no cell range, so it stays as is.
const PHONETIC_INFO: u16 = 0x0219;
/// Opaque sheet records that hold no cell reference: margins, print options, page setup and
/// the header/footer block.
const SAFE_OPAQUE: [u16; 5] = [0x01DC, 0x01DD, 0x01DE, 0x01DF, 0x01E0];

const MAX_SHEET_NAME: usize = 31;

/// Rewrites formula tokens: the new tokens (same length), `None` when unchanged, or why not.
type Rewrite<'a> = dyn Fn(&[u8]) -> Result<Option<Vec<u8>>, String> + 'a;
const WORKSHEET_TYPE: &str = "application/vnd.ms-excel.worksheet";
const REL_WORKSHEET: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet";

fn err(reason: impl Into<String>) -> SaveError {
    SaveError {
        code: "xlsb_structure_unsupported",
        reason: reason.into(),
    }
}

fn corrupt(e: super::XlsbError) -> SaveError {
    SaveError {
        code: "xlsb_corrupt",
        reason: e.to_string(),
    }
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    b.get(i..i + 4)
        .map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn put_u32(b: &mut [u8], i: usize, v: u32) {
    b[i..i + 4].copy_from_slice(&v.to_le_bytes());
}

/// One record: its type and body, and its original bytes while unchanged.
#[derive(Clone)]
struct Rec {
    rt: u16,
    body: Vec<u8>,
    raw: Option<Vec<u8>>,
}

impl Rec {
    fn new(rt: u16, body: Vec<u8>) -> Self {
        Rec {
            rt,
            body,
            raw: None,
        }
    }

    fn body_mut(&mut self) -> &mut Vec<u8> {
        self.raw = None;
        &mut self.body
    }
}

fn parse(data: &[u8]) -> Result<Vec<Rec>, SaveError> {
    Ok(records::all(data)
        .map_err(corrupt)?
        .into_iter()
        .map(|r| Rec {
            rt: r.rt,
            body: data[r.body.clone()].to_vec(),
            raw: Some(data[r.header.start..r.body.end].to_vec()),
        })
        .collect())
}

fn serialize(recs: &[Rec]) -> Vec<u8> {
    let mut out = Vec::new();
    for r in recs {
        match &r.raw {
            Some(raw) => out.extend_from_slice(raw),
            None => put_record(&mut out, r.rt, &r.body),
        }
    }
    out
}

/// A BrtBundleSh body: (state and tab id, relationship id, name).
fn bundle_fields(body: &[u8]) -> ([u8; 8], Option<String>, String) {
    let mut head = [0u8; 8];
    head.copy_from_slice(body.get(..8).unwrap_or(&[0; 8]));
    let mut c = Rd::new(body.get(8..).unwrap_or_default());
    let rel = c.nullable_wide();
    let name = c.wide();
    (head, rel, name)
}

fn wide(out: &mut Vec<u8>, s: &str) {
    let units: Vec<u16> = s.encode_utf16().collect();
    out.extend((units.len() as u32).to_le_bytes());
    out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
}

fn bundle_body(head: [u8; 8], rel: Option<&str>, name: &str) -> Vec<u8> {
    let mut b = head.to_vec();
    match rel {
        Some(r) => wide(&mut b, r),
        None => b.extend(u32::MAX.to_le_bytes()),
    }
    wide(&mut b, name);
    b
}

/// Where the tokens of a BrtName body start and how many bytes they take.
fn name_rgce(body: &[u8]) -> Option<(usize, usize)> {
    let cch = u32_at(body, 9) as usize;
    let at = 13usize.checked_add(cch.checked_mul(2)?)?;
    let cce = u32_at(body, at) as usize;
    let start = at + 4;
    (start.checked_add(cce)? <= body.len()).then_some((start, cce))
}

/// The tokens of a formula cell record: (where they start, how many bytes).
fn cell_rgce(t: u16, body: &[u8]) -> Option<(usize, usize)> {
    let value = match t {
        rt::FMLA_NUM => 8,
        rt::FMLA_BOOL | rt::FMLA_ERROR => 1,
        rt::FMLA_STRING => 4 + 2 * u32_at(body, 8) as usize,
        _ => return None,
    };
    let at = 8 + value + 2;
    let cce = u32_at(body, at) as usize;
    (at + 4 + cce <= body.len()).then_some((at + 4, cce))
}

/// The tokens of a BrtShrFmla (`array` false) or BrtArrFmla body.
fn block_rgce(body: &[u8], array: bool) -> Option<(usize, usize)> {
    let at = 16 + usize::from(array);
    let cce = u32_at(body, at) as usize;
    (at + 4 + cce <= body.len()).then_some((at + 4, cce))
}

/// The extra data (`rgcb`, with its size field) after tokens ending at `end`.
fn rgcb_of(body: &[u8], end: usize) -> Vec<u8> {
    body.get(end..).unwrap_or_default().to_vec()
}

fn is_cell(t: u16) -> bool {
    matches!(t, 0x0001..=0x0012) && t != rt::SST_ITEM || t == rt::CELL_RSTRING
}

fn is_short(t: u16) -> bool {
    (rt::SHORT_BLANK..=rt::SHORT_ISST).contains(&t)
}

/// One sheet of the workbook.
struct Sheet {
    name: String,
    /// The worksheet part; `None` for chart and macro sheets.
    part: Option<String>,
    data: Option<Vec<u8>>,
    dirty: bool,
    /// The part has relationships other than printer settings (comments, drawings, tables,
    /// hyperlink targets): content anchored to cells that a structural edit cannot move.
    linked: bool,
    /// Why a row or column edit cannot move the parts related to it, if so
    /// ([`objects_out::blocked_by`]).
    blocked: Option<String>,
    /// Its relationships part and text, the binary index, the drawing and the tables.
    rels: Option<(String, String)>,
    index: Option<String>,
    drawing: Option<String>,
    tables: Vec<String>,
    /// The part has threaded comments, anchored to cells a row or column edit would move.
    threaded: bool,
    /// The sheet's comments part and VML drawing, when it has notes.
    notes: (Option<String>, Option<String>),
}

/// The package parts a structural edit changes.
struct Wb {
    book_part: String,
    book: Vec<Rec>,
    rels_part: String,
    rels: String,
    types: String,
    sheets: Vec<Sheet>,
    /// Every entry of the original package.
    entries: Vec<String>,
    /// Chart parts (and chart sheets) and their text, which names sheets in ranges.
    charts: Vec<(String, String)>,
    /// Drawings, charts and tables as they stand, and those a row or column edit changed.
    objects: BTreeMap<String, Vec<u8>>,
    objects_dirty: BTreeSet<String>,
    removed: BTreeSet<String>,
    added: BTreeMap<String, Vec<u8>>,
    /// Notes parts (comments, VML drawings) as they stand, and those a step changed.
    note_parts: BTreeMap<String, Vec<u8>>,
    notes_dirty: BTreeSet<String>,
}

/// The `_rels` part of `part`.
fn rels_of(part: &str) -> String {
    match part.rsplit_once('/') {
        Some((dir, file)) => format!("{dir}/_rels/{file}.rels"),
        None => format!("_rels/{part}.rels"),
    }
}

/// `xml` without the empty element `<tag …/>` that holds `attr`.
fn drop_element(xml: &mut String, tag: &str, attr: &str) {
    let Some(at) = xml.find(attr) else {
        return;
    };
    let open = format!("<{tag}");
    let (Some(start), Some(end)) = (xml[..at].rfind(&open), xml[at..].find("/>")) else {
        return;
    };
    xml.replace_range(start..at + end + 2, "");
}

fn insert_before(xml: &mut String, close: &str, element: &str) -> Result<(), SaveError> {
    let at = xml
        .rfind(close)
        .ok_or_else(|| err(format!("the package has no {close}")))?;
    xml.insert_str(at, element);
    Ok(())
}

fn xml_attr(v: &str) -> String {
    v.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

impl Wb {
    fn open(original: &[u8]) -> Result<Self, SaveError> {
        let parts = super::convert::parts(original).map_err(corrupt)?;
        let mut pkg = Package::open(original).map_err(corrupt)?;
        let entries: Vec<String> = super::save::entries(original)
            .map_err(err)?
            .into_iter()
            .map(|e| e.0)
            .collect();
        let text = |pkg: &mut Package, name: &str| -> Result<String, SaveError> {
            let bytes = pkg
                .part(name, MAX_PART_BYTES)
                .map_err(corrupt)?
                .ok_or_else(|| err(format!("{name} is missing")))?;
            String::from_utf8(bytes).map_err(|_| err(format!("{name} is not UTF-8")))
        };
        if entries.iter().any(|e| e.starts_with("xl/pivotCache/")) {
            return Err(err(
                "the workbook has pivot tables, whose sources cannot move in .xlsb yet",
            ));
        }
        let book_part = entries
            .iter()
            .find(|e| e.ends_with("workbook.bin"))
            .cloned()
            .unwrap_or_else(|| "xl/workbook.bin".into());
        let rels_part = rels_of(&book_part);
        let rels = text(&mut pkg, &rels_part)?;
        let types = text(&mut pkg, "[Content_Types].xml")?;
        let mut charts = Vec::new();
        for e in entries.iter().filter(|e| {
            e.starts_with("xl/charts/") && e.ends_with(".xml") || e.starts_with("xl/chartsheets/")
        }) {
            if let Some(b) = pkg.part(e, MAX_PART_BYTES).map_err(corrupt)? {
                charts.push((e.clone(), String::from_utf8_lossy(&b).into_owned()));
            }
        }
        let sheets = parts
            .sheets
            .into_iter()
            .map(|(name, part)| Sheet {
                name,
                part,
                data: None,
                dirty: false,
                linked: false,
                blocked: None,
                threaded: false,
                notes: (None, None),
                rels: None,
                index: None,
                drawing: None,
                tables: Vec::new(),
            })
            .collect();
        let mut wb = Wb {
            book_part,
            book: parse(&parts.book)?,
            rels_part,
            rels,
            types,
            sheets,
            entries,
            charts,
            objects: BTreeMap::new(),
            objects_dirty: BTreeSet::new(),
            removed: BTreeSet::new(),
            added: BTreeMap::new(),
            note_parts: BTreeMap::new(),
            notes_dirty: BTreeSet::new(),
        };
        for i in 0..wb.sheets.len() {
            if let Some(p) = wb.sheets[i].part.clone() {
                wb.sheets[i].data = pkg.part(&p, MAX_PART_BYTES).map_err(corrupt)?;
                if let Some(rels) = pkg.part(&rels_of(&p), MAX_PART_BYTES).map_err(corrupt)? {
                    let rels = String::from_utf8_lossy(&rels);
                    let has = |r: &str, kind: &str| r.contains(&format!("/{kind}\""));
                    let all: Vec<&str> = rels.split("<Relationship ").skip(1).collect();
                    wb.sheets[i].linked = all.iter().any(|r| !has(r, "printerSettings"));
                    wb.sheets[i].threaded = all.iter().any(|r| has(r, "threadedComment"));
                    let list = pkg.rels(&p).map_err(corrupt)?;
                    let types: Vec<String> = list.iter().map(|r| r.1.clone()).collect();
                    let of = |kind: &str| {
                        list.iter()
                            .filter(|r| r.1.ends_with(kind))
                            .map(|r| r.2.clone())
                            .collect::<Vec<_>>()
                    };
                    let s = &mut wb.sheets[i];
                    s.blocked = objects_out::blocked_by(&types);
                    s.rels = Some((rels_of(&p), rels.to_string()));
                    s.index = list
                        .iter()
                        .find(|r| objects_out::is_index_type(&r.1))
                        .map(|r| r.2.clone());
                    s.drawing = of("/drawing").into_iter().next();
                    s.tables = of("/table");
                    for o in s.drawing.iter().chain(&s.tables) {
                        if let Some(b) = pkg.part(o, MAX_PART_BYTES).map_err(corrupt)? {
                            wb.objects.insert(o.clone(), b);
                        }
                    }
                    let notes = notes_out::parts_of(&list);
                    for n in [&notes.0, &notes.1].into_iter().flatten() {
                        if let Some(b) = pkg.part(n, MAX_PART_BYTES).map_err(corrupt)? {
                            wb.note_parts.insert(n.clone(), b);
                        }
                    }
                    wb.sheets[i].notes = notes;
                }
            }
        }
        // Formula cells move: the calculation chain is rebuilt by Excel.
        if let Some(chain) = wb
            .entries
            .iter()
            .find(|e| e.ends_with("calcChain.bin"))
            .cloned()
        {
            wb.remove_part(&chain);
        }
        Ok(wb)
    }

    fn names(&self) -> Vec<String> {
        self.sheets.iter().map(|s| s.name.clone()).collect()
    }

    fn index_of(&self, name: &str) -> Result<usize, SaveError> {
        self.sheets
            .iter()
            .position(|s| s.name == name)
            .ok_or_else(|| err(format!("no sheet `{name}` in the .xlsb")))
    }

    fn bundle_indexes(&self) -> Vec<usize> {
        (0..self.book.len())
            .filter(|&i| self.book[i].rt == rt::BUNDLE_SH)
            .collect()
    }

    /// The external-sheet entries and supporting books, as the shifter takes them.
    fn book_refs(&self) -> (Vec<(u16, i16, i16)>, Vec<SupBook>) {
        let mut xti = Vec::new();
        let mut sups = Vec::new();
        for r in &self.book {
            match r.rt {
                rt::SUP_SELF | rt::SUP_SAME => sups.push(SupBook::Own),
                rt::BEGIN_SUP_BOOK => sups.push(SupBook::External),
                rt::EXTERN_SHEET => {
                    let n = (u32_at(&r.body, 0) as usize).min(r.body.len().saturating_sub(4) / 12);
                    let small = |v: u32| i16::try_from(v as i32).unwrap_or(-1);
                    xti = (0..n)
                        .map(|k| {
                            let at = 4 + 12 * k;
                            (
                                u16::try_from(u32_at(&r.body, at)).unwrap_or(u16::MAX),
                                small(u32_at(&r.body, at + 4)),
                                small(u32_at(&r.body, at + 8)),
                            )
                        })
                        .collect();
                }
                _ => {}
            }
        }
        (xti, sups)
    }

    fn sheet_mentioned_by_chart(&self, name: &str) -> bool {
        let quoted = format!("'{}'!", name.replace('\'', "''"));
        let plain = format!("{name}!");
        self.charts
            .iter()
            .any(|(_, c)| c.contains(&xml_attr(&quoted)) || c.contains(&xml_attr(&plain)))
    }

    fn remove_part(&mut self, part: &str) {
        self.removed.insert(part.to_string());
        let rels = rels_of(part);
        if self.entries.contains(&rels) {
            self.removed.insert(rels);
        }
        let target = part
            .strip_prefix(self.book_part.rsplit_once('/').map_or("", |d| d.0))
            .map(|t| t.trim_start_matches('/'))
            .unwrap_or(part)
            .to_string();
        drop_element(
            &mut self.rels,
            "Relationship",
            &format!("Target=\"{}\"", xml_attr(&target)),
        );
        drop_element(
            &mut self.types,
            "Override",
            &format!("PartName=\"/{}\"", xml_attr(part)),
        );
    }

    /// The remap of every sheet index (`None`: deleted) applied to the workbook records.
    fn remap_sheets(&mut self, map: &dyn Fn(usize) -> Option<usize>) -> Result<(), SaveError> {
        let count = self.sheets.len();
        for r in self.book.iter_mut() {
            match r.rt {
                rt::EXTERN_SHEET => {
                    let n = (u32_at(&r.body, 0) as usize).min(r.body.len().saturating_sub(4) / 12);
                    let body = r.body_mut();
                    for k in 0..n {
                        let at = 4 + 12 * k;
                        let (first, last) =
                            (u32_at(body, at + 4) as i32, u32_at(body, at + 8) as i32);
                        if first < 0 || last < 0 {
                            continue;
                        }
                        let (a, z) = (map(first as usize), map(last as usize));
                        let (na, nz) = match (a, z) {
                            _ if first == last => (a, a),
                            (Some(a), Some(z)) if a < z && z - a == (last - first) as usize => {
                                (Some(a), Some(z))
                            }
                            _ => {
                                return Err(err(
                                    "a formula refers to a range of sheets (Sheet1:Sheet3), which cannot change order in .xlsb yet",
                                ))
                            }
                        };
                        let v = |o: Option<usize>| o.map_or(-1i32, |v| v as i32) as u32;
                        put_u32(body, at + 4, v(na));
                        put_u32(body, at + 8, v(nz));
                    }
                }
                rt::NAME => {
                    let itab = u32_at(&r.body, 5);
                    if itab != u32::MAX {
                        let new = map(itab as usize)
                            .ok_or_else(|| err("a sheet with its own defined names (such as a print area) cannot be deleted in .xlsb yet"))?;
                        put_u32(r.body_mut(), 5, new as u32);
                    }
                }
                rt::BOOK_VIEW if r.body.len() >= 28 => {
                    let body = r.body_mut();
                    for at in [20, 24] {
                        let old = u32_at(body, at) as usize;
                        let new = map(old)
                            .or_else(|| map(old + 1))
                            .unwrap_or(0)
                            .min(count.saturating_sub(1));
                        put_u32(body, at, new as u32);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// The package with the replayed parts.
    fn assemble(&self, original: &[u8]) -> Result<Vec<u8>, SaveError> {
        let mut dirty: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        dirty.insert(self.book_part.clone(), serialize(&self.book));
        dirty.insert(self.rels_part.clone(), self.rels.clone().into_bytes());
        dirty.insert(
            "[Content_Types].xml".into(),
            self.types.clone().into_bytes(),
        );
        for s in &self.sheets {
            if let (true, Some(p), Some(d)) = (s.dirty, &s.part, &s.data) {
                if !self.added.contains_key(p) {
                    dirty.insert(p.clone(), d.clone());
                }
            }
        }
        for n in &self.notes_dirty {
            dirty.insert(n.clone(), self.note_parts[n].clone());
        }
        for o in &self.objects_dirty {
            dirty.insert(o.clone(), self.objects[o].clone());
        }
        // A rewritten sheet's binary index points at old offsets: drop it.
        let mut removed = self.removed.clone();
        let mut types = self.types.clone();
        for s in self.sheets.iter().filter(|s| s.dirty) {
            let (Some(index), Some((rels_part, rels))) = (&s.index, &s.rels) else {
                continue;
            };
            if removed.contains(rels_part) {
                continue;
            }
            removed.insert(index.clone());
            types = objects_out::without_index_type(&types, index);
            if let Some(r) = objects_out::without_index_rel(rels) {
                dirty.insert(rels_part.clone(), r.into_bytes());
            }
        }
        dirty.insert("[Content_Types].xml".into(), types.into_bytes());
        let mut added = self.added.clone();
        for s in &self.sheets {
            if let (Some(p), Some(d)) = (&s.part, &s.data) {
                if let Some(slot) = added.get_mut(p) {
                    *slot = d.clone();
                }
            }
        }
        super::save::repack_with(original, &dirty, &removed, &added)
    }
}

/// Replays the structural steps of `scope` on `original`, ending in the twin's sheet order.
pub(super) fn apply(
    original: &[u8],
    scope: &EditScope,
    final_names: &[String],
) -> Result<Vec<u8>, SaveError> {
    let mut wb = Wb::open(original)?;
    for step in &scope.steps {
        match step {
            Step::AddSheet(name) => add_sheet(&mut wb, name)?,
            Step::Edit(RefEdit::Insert { sheet, axis, at, n }) => {
                row_col(&mut wb, sheet, *axis, *at, *n, true)?
            }
            Step::Edit(RefEdit::Delete { sheet, axis, at, n }) => {
                row_col(&mut wb, sheet, *axis, *at, *n, false)?
            }
            Step::Edit(RefEdit::Rename { from, to }) => rename(&mut wb, from, to)?,
            Step::Edit(RefEdit::DeleteSheet { name }) => delete_sheet(&mut wb, name)?,
            Step::Edit(e) => return Err(err(format!("{e:?} is not saved to .xlsb yet"))),
        }
    }
    if wb.names() != final_names {
        reorder(&mut wb, final_names)?;
    }
    wb.assemble(original)
}

fn check_name(wb: &Wb, name: &str) -> Result<(), SaveError> {
    let bad = name.is_empty()
        || name.encode_utf16().count() > MAX_SHEET_NAME
        || name.contains(['[', ']', ':', '*', '?', '/', '\\']);
    if bad {
        return Err(err(format!("`{name}` is not a valid sheet name")));
    }
    if wb
        .names()
        .iter()
        .any(|n| n.to_lowercase() == name.to_lowercase())
    {
        return Err(err(format!("a sheet `{name}` already exists")));
    }
    Ok(())
}

fn rename(wb: &mut Wb, from: &str, to: &str) -> Result<(), SaveError> {
    let i = wb.index_of(from)?;
    check_name(wb, to)?;
    if wb.sheet_mentioned_by_chart(from) {
        return Err(err(format!(
            "a chart uses `{from}`; renaming it is not saved to .xlsb yet"
        )));
    }
    let at = wb.bundle_indexes()[i];
    let (head, rel, _) = bundle_fields(&wb.book[at].body);
    *wb.book[at].body_mut() = bundle_body(head, rel.as_deref(), to);
    wb.sheets[i].name = to.to_string();
    Ok(())
}

fn delete_sheet(wb: &mut Wb, name: &str) -> Result<(), SaveError> {
    let k = wb.index_of(name)?;
    if wb.sheets.len() < 2 {
        return Err(err("a workbook keeps at least one sheet"));
    }
    let Some(part) = wb.sheets[k].part.clone() else {
        return Err(err(format!(
            "`{name}` is a chart or macro sheet; deleting it is not saved to .xlsb yet"
        )));
    };
    if wb.sheets[k].threaded {
        return Err(err(format!(
            "`{name}` has threaded comments; deleting it is not saved to .xlsb yet"
        )));
    }
    if wb.sheets[k].linked {
        return Err(err(format!(
            "`{name}` has comments, pictures, tables or links; deleting it is not saved to .xlsb yet"
        )));
    }
    if wb.sheet_mentioned_by_chart(name) {
        return Err(err(format!(
            "a chart uses `{name}`; deleting it is not saved to .xlsb yet"
        )));
    }
    // References to the sheet become `#REF!`, as Excel writes them.
    let (xti, books) = wb.book_refs();
    let gone: Vec<u16> = (0..xti.len() as u16)
        .filter(|&i| {
            let (book, first, last) = xti[i as usize];
            matches!(books.get(book as usize), Some(SupBook::Own))
                && first == last
                && usize::try_from(first).ok() == Some(k)
        })
        .collect();
    if !gone.is_empty() {
        let drop = |t: &[u8]| shift::drop_sheet(t, &gone, Biff::V12);
        for r in wb.book.iter_mut().filter(|r| r.rt == rt::NAME) {
            let Some((a, cce)) = name_rgce(&r.body) else {
                continue;
            };
            if let Some(new) =
                drop(&r.body[a..a + cce]).map_err(|why| err(format!("a defined name: {why}")))?
            {
                r.body_mut()[a..a + cce].copy_from_slice(&new);
            }
        }
        for s in wb.sheets.iter_mut() {
            let Some(data) = &s.data else {
                continue;
            };
            if let Some(new) = rewrite_formulas(&parse(data)?, &s.name, &drop, true)? {
                s.data = Some(serialize(&new));
                s.dirty = true;
            }
        }
    }
    let at = wb.bundle_indexes()[k];
    wb.book.remove(at);
    wb.sheets.remove(k);
    if wb.added.remove(&part).is_none() {
        wb.remove_part(&part);
    } else {
        drop_element(
            &mut wb.types,
            "Override",
            &format!("PartName=\"/{}\"", xml_attr(&part)),
        );
        let target = part.trim_start_matches("xl/");
        drop_element(
            &mut wb.rels,
            "Relationship",
            &format!("Target=\"{}\"", xml_attr(target)),
        );
    }
    wb.remap_sheets(&|i| match i.cmp(&k) {
        std::cmp::Ordering::Less => Some(i),
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(i - 1),
    })
}

/// A worksheet part with no cells.
fn empty_sheet() -> Vec<u8> {
    let mut out = Vec::new();
    put_record(&mut out, rt::BEGIN_SHEET, &[]);
    put_record(&mut out, rt::WS_DIM, &[0; 16]);
    put_record(&mut out, rt::BEGIN_SHEET_DATA, &[]);
    put_record(&mut out, rt::END_SHEET_DATA, &[]);
    put_record(&mut out, rt::END_SHEET, &[]);
    out
}

fn add_sheet(wb: &mut Wb, name: &str) -> Result<(), SaveError> {
    check_name(wb, name)?;
    let taken = |p: &str| {
        wb.entries.iter().any(|e| e == p) && !wb.removed.contains(p) || wb.added.contains_key(p)
    };
    let n = (1..)
        .find(|n| !taken(&format!("xl/worksheets/sheet{n}.bin")))
        .unwrap_or(1);
    let part = format!("xl/worksheets/sheet{n}.bin");
    let rid = (1..)
        .map(|k| format!("rId{k}"))
        .find(|id| !wb.rels.contains(&format!("Id=\"{id}\"")))
        .unwrap_or_default();
    let tab = wb
        .bundle_indexes()
        .iter()
        .map(|&i| u32_at(&wb.book[i].body, 4))
        .max()
        .unwrap_or(0)
        + 1;
    let mut head = [0u8; 8];
    head[4..].copy_from_slice(&tab.to_le_bytes());
    let end = wb
        .book
        .iter()
        .position(|r| r.rt == rt::END_BUNDLE_SHS)
        .ok_or_else(|| err("the workbook has no sheet list"))?;
    wb.book.insert(
        end,
        Rec::new(rt::BUNDLE_SH, bundle_body(head, Some(&rid), name)),
    );
    insert_before(
        &mut wb.rels,
        "</Relationships>",
        &format!(
            r#"<Relationship Id="{rid}" Type="{REL_WORKSHEET}" Target="worksheets/sheet{n}.bin"/>"#
        ),
    )?;
    insert_before(
        &mut wb.types,
        "</Types>",
        &format!(r#"<Override PartName="/{part}" ContentType="{WORKSHEET_TYPE}"/>"#),
    )?;
    let data = empty_sheet();
    wb.added.insert(part.clone(), data.clone());
    wb.sheets.push(Sheet {
        name: name.to_string(),
        part: Some(part),
        data: Some(data),
        dirty: true,
        linked: false,
        blocked: None,
        threaded: false,
        notes: (None, None),
        rels: None,
        index: None,
        drawing: None,
        tables: Vec::new(),
    });
    Ok(())
}

fn reorder(wb: &mut Wb, final_names: &[String]) -> Result<(), SaveError> {
    let names = wb.names();
    if final_names.len() != names.len() {
        return Err(err("the sheets of the edit do not match the .xlsb"));
    }
    // perm[new] = old
    let perm: Vec<usize> = final_names
        .iter()
        .map(|n| wb.index_of(n))
        .collect::<Result<_, _>>()?;
    let at = wb.bundle_indexes();
    let bundles: Vec<Rec> = at.iter().map(|&i| wb.book[i].clone()).collect();
    for (new, &old) in perm.iter().enumerate() {
        wb.book[at[new]] = bundles[old].clone();
    }
    let mut sheets: Vec<Option<Sheet>> = std::mem::take(&mut wb.sheets)
        .into_iter()
        .map(Some)
        .collect();
    wb.sheets = perm.iter().filter_map(|&old| sheets[old].take()).collect();
    let inverse: BTreeMap<usize, usize> = perm.iter().enumerate().map(|(n, &o)| (o, n)).collect();
    wb.remap_sheets(&|i| inverse.get(&i).copied())
}

/// Opaque records of the edited sheet a row or column edit can keep or move: sheet
/// protection, the autofilter and its filters, conditional formats and validations (their
/// ranges move, [`ranges`]), hyperlinks, cell metadata and phonetic settings.
fn movable_record(t: u16) -> bool {
    SAFE_OPAQUE.contains(&t)
        || NO_REFS.contains(&t)
        || matches!(
            t,
            PROTECTION
                | HLINK
                | DVAL
                | DVALS_END
                | VALIDATIONS
                | LEGACY_DRAWING
                | DRAWING
                | CELL_META
                | PHONETIC_INFO
        )
        || (LIST_PARTS..=LIST_PARTS + 2).contains(&t)
        || (AUTO_FILTER..=FILTERS_LAST).contains(&t)
        || (COND_FORMATS..=CF_LAST).contains(&t)
}

/// Refuses an edit on a sheet with records it cannot move: unknown records, a filter whose
/// columns the edit renumbers, a rule or validation formula that refers to moving cells.
fn check_rich(
    recs: &[Rec],
    edit: &Edit,
    scope: &Scope,
    fail: &dyn Fn(String) -> SaveError,
) -> Result<(), SaveError> {
    if let Some(r) = recs
        .iter()
        .find(|r| !records::known(r.rt) && !movable_record(r.rt))
    {
        return Err(fail(blocker(r.rt)));
    }
    if recs
        .iter()
        .any(|r| r.rt == PHONETIC_INFO && r.body.len() != 10)
    {
        return Err(fail("phonetic settings with cell ranges".into()));
    }
    let filtered = recs.iter().any(|r| r.rt == FILTER_COLUMN);
    for r in recs {
        match r.rt {
            AUTO_FILTER if filtered && edit.axis == Axis::Col => {
                if ranges::of(r.rt, &r.body).is_some_and(|v| ranges::cuts(edit, v[0])) {
                    return Err(fail("a filter on the columns".into()));
                }
            }
            ranges::CF_RULE | DVAL => {
                let what = if r.rt == DVAL {
                    "data validation"
                } else {
                    "conditional formats"
                };
                let spans = ranges::formulas(r.rt, &r.body).ok_or_else(|| fail(what.into()))?;
                for (a, z) in spans {
                    if !matches!(shift::shift(&r.body[a..z], scope), Ok(None)) {
                        return Err(fail(format!("{what} with formulas")));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn blocker(t: u16) -> String {
    match t {
        HLINK => "hyperlinks".into(),
        COND_FORMATS => "conditional formats".into(),
        VALIDATIONS => "data validation".into(),
        DRAWING => "pictures or charts".into(),
        LEGACY_DRAWING => "comments".into(),
        AUTO_FILTER => "a filter".into(),
        LIST_PARTS => "a table".into(),
        _ => format!("records (0x{t:04X})"),
    }
}

fn row_col(
    wb: &mut Wb,
    sheet: &str,
    axis: refs::Axis,
    at: u32,
    n: u32,
    insert: bool,
) -> Result<(), SaveError> {
    let k = wb.index_of(sheet)?;
    let edit = Edit {
        sheet: k,
        axis: if axis == refs::Axis::Row {
            Axis::Row
        } else {
            Axis::Col
        },
        at,
        n,
        insert,
        biff: Biff::V12,
    };
    let fail = |what: String| {
        err(format!(
            "`{sheet}` has {what} whose cells cannot move in .xlsb yet"
        ))
    };
    if wb.sheets[k].part.is_none() {
        return Err(err(format!("`{sheet}` is not a worksheet")));
    }
    if wb.sheets[k].threaded {
        return Err(fail("threaded comments".into()));
    }
    if let Some(why) = wb.sheets[k].blocked.clone() {
        return Err(fail(why));
    }
    let (comments, vml) = wb.sheets[k].notes.clone();
    let vml_text = match &vml {
        Some(v) => {
            let raw = wb.note_parts.get(v).cloned().unwrap_or_default();
            let text = String::from_utf8(raw).map_err(|_| err(format!("{v} is not UTF-8")))?;
            if notes_out::has_other_shapes(&text) {
                return Err(fail("form controls or shapes in its drawing".into()));
            }
            Some((v.clone(), text))
        }
        None => None,
    };
    let (xti, books) = wb.book_refs();
    let scope = |home| Scope {
        edit,
        home,
        externsheets: &xti,
        supbooks: &books,
    };
    // Names.
    for r in wb.book.iter_mut().filter(|r| r.rt == rt::NAME) {
        let Some((a, cce)) = name_rgce(&r.body) else {
            continue;
        };
        if let Some(new) = shift::shift(&r.body[a..a + cce], &scope(None))
            .map_err(|why| err(format!("a defined name: {why}")))?
        {
            r.body_mut()[a..a + cce].copy_from_slice(&new);
        }
    }
    for (i, s) in wb.sheets.iter_mut().enumerate() {
        let Some(data) = &s.data else {
            continue;
        };
        let recs = parse(data)?;
        let new = if i == k {
            check_rich(&recs, &edit, &scope(Some(k)), &fail)?;
            Some(edited_sheet(&recs, &edit, &scope(Some(k)), &fail)?)
        } else {
            let moved = |t: &[u8]| shift::shift(t, &scope(Some(i)));
            rewrite_formulas(&recs, &s.name, &moved, false)?
        };
        if let Some(new) = new {
            s.data = Some(serialize(&new));
            s.dirty = true;
        }
    }
    // Notes follow their cells; a note whose cell is deleted goes.
    if let Some(c) = comments.filter(|c| wb.note_parts.contains_key(c)) {
        if let Some(new) = notes_out::moved_comments(&wb.note_parts[&c], &edit)? {
            wb.note_parts.insert(c.clone(), new);
            wb.notes_dirty.insert(c);
        }
    }
    if let Some((v, text)) = vml_text {
        if let Some(new) = notes_out::moved_vml(&text, &edit) {
            wb.note_parts.insert(v.clone(), new.into_bytes());
            wb.notes_dirty.insert(v);
        }
    }
    let step = if insert {
        RefEdit::Insert {
            sheet: sheet.to_string(),
            axis,
            at,
            n,
        }
    } else {
        RefEdit::Delete {
            sheet: sheet.to_string(),
            axis,
            at,
            n,
        }
    };
    move_objects(wb, k, &step).map_err(fail)
}

/// The drawing anchors and tables of sheet `k`, and the chart formulas of the workbook,
/// follow `step` ([`objects_out`]).
fn move_objects(wb: &mut Wb, k: usize, step: &RefEdit) -> Result<(), String> {
    let s = &wb.sheets[k];
    let mut changed: Vec<(String, Vec<u8>)> = Vec::new();
    for t in &s.tables {
        if let Some(new) = objects_out::moved_table(&wb.objects[t], step)? {
            changed.push((t.clone(), new));
        }
    }
    if let Some(d) = s.drawing.as_ref().filter(|d| wb.objects.contains_key(*d)) {
        let text = std::str::from_utf8(&wb.objects[d]).map_err(|_| format!("{d}: not UTF-8"))?;
        if let Some(new) = objects_out::moved_anchors(text, step) {
            changed.push((d.clone(), new.into_bytes()));
        }
    }
    for (name, text) in wb.charts.iter_mut().filter(|c| c.0.ends_with(".xml")) {
        if let Some(new) = objects_out::moved_chart(text, step) {
            *text = new.clone();
            changed.push((name.clone(), new.into_bytes()));
        }
    }
    for (name, data) in changed {
        wb.objects.insert(name.clone(), data);
        wb.objects_dirty.insert(name);
    }
    Ok(())
}

/// Moves 3D references to the edited sheet in the formulas of another sheet; `None` when
/// none changed.
/// Rewrites the tokens of every formula of a sheet (cells, shared and array formulas) with
/// `f`; `None` when none changed. A shared formula that would change is refused unless
/// `shared_ok` (its tokens may hold offsets).
fn rewrite_formulas(
    recs: &[Rec],
    name: &str,
    f: &Rewrite,
    shared_ok: bool,
) -> Result<Option<Vec<Rec>>, SaveError> {
    let mut out = recs.to_vec();
    let mut changed = false;
    for r in out.iter_mut() {
        let at = match r.rt {
            rt::SHR_FMLA => block_rgce(&r.body, false),
            rt::ARR_FMLA => block_rgce(&r.body, true),
            t => cell_rgce(t, &r.body),
        };
        let Some((a, cce)) = at else {
            continue;
        };
        let moved =
            f(&r.body[a..a + cce]).map_err(|why| err(format!("a formula on `{name}`: {why}")))?;
        if let Some(new) = moved {
            if r.rt == rt::SHR_FMLA && !shared_ok {
                return Err(err(format!(
                    "a shared formula on `{name}` refers to the edited sheet; it cannot move in .xlsb yet"
                )));
            }
            r.body_mut()[a..a + cce].copy_from_slice(&new);
            changed = true;
        }
    }
    Ok(changed.then_some(out))
}

/// A shared or array formula: its range (r1, r2, c1, c2), tokens and extra data.
struct Block {
    range: (u32, u32, u32, u32),
    tokens: Vec<u8>,
    extra: Vec<u8>,
}

impl Block {
    fn anchored_at(&self, row: u32, col: u32) -> bool {
        self.range.0 == row && self.range.2 == col
    }
}

fn rfx(body: &[u8]) -> (u32, u32, u32, u32) {
    (
        u32_at(body, 0),
        u32_at(body, 4),
        u32_at(body, 8),
        u32_at(body, 12),
    )
}

/// The records of the edited sheet after the row/column edit.
fn edited_sheet(
    recs: &[Rec],
    edit: &Edit,
    scope: &Scope,
    fail: &dyn Fn(String) -> SaveError,
) -> Result<Vec<Rec>, SaveError> {
    let rows = edit.axis == Axis::Row;
    let blocks = |t: u16| -> Vec<Block> {
        recs.iter()
            .filter(|r| r.rt == t)
            .filter_map(|r| {
                let (a, cce) = block_rgce(&r.body, t == rt::ARR_FMLA)?;
                Some(Block {
                    range: rfx(&r.body),
                    tokens: r.body[a..a + cce].to_vec(),
                    extra: rgcb_of(&r.body, a + cce),
                })
            })
            .collect()
    };
    let shared = blocks(rt::SHR_FMLA);
    let arrays = blocks(rt::ARR_FMLA);
    let mut out: Vec<Rec> = Vec::with_capacity(recs.len());
    let (mut row, mut new_row): (u32, Option<u32>) = (0, Some(0));
    let mut last_col = u32::MAX;
    let mut kept = true;
    let mut in_data = false;
    let mut merges = 0u32;
    let mut cols_open: Option<usize> = None;
    // A BrtACBegin … BrtACEnd block (the row descent) before a row header goes with that row.
    let (mut pending, mut ac_open): (Vec<Rec>, bool) = (Vec::new(), false);
    for r in recs {
        match r.rt {
            rt::BEGIN_SHEET_DATA => in_data = true,
            rt::END_SHEET_DATA => in_data = false,
            _ => {}
        }
        let mut r = r.clone();
        if in_data && (r.rt == AC_BEGIN || ac_open) {
            ac_open = r.rt != AC_END;
            pending.push(r);
            continue;
        }
        if !pending.is_empty() && r.rt != rt::ROW_HDR {
            if new_row.is_some() || !in_data {
                out.append(&mut pending);
            }
            pending.clear();
        }
        if in_data && r.rt == rt::ROW_HDR {
            row = u32_at(&r.body, 0);
            last_col = u32::MAX;
            kept = true;
            new_row = if rows { edit.index(row) } else { Some(row) };
            if let Some(nr) = new_row {
                if nr != row {
                    put_u32(r.body_mut(), 0, nr);
                }
                out.append(&mut pending);
                out.push(r);
            }
            pending.clear();
            continue;
        }
        if in_data && new_row.is_none() {
            // A deleted row: its cells and their attached records go with it.
            if let Some(b) = arrays.iter().find(|b| b.range.0 == row) {
                if edit.index(b.range.1).is_some() {
                    return Err(fail("an array formula".into()));
                }
            }
            continue;
        }
        if in_data && is_cell(r.rt) {
            let col = if is_short(r.rt) {
                last_col.wrapping_add(1)
            } else {
                u32_at(&r.body, 0)
            };
            last_col = col;
            let new_col = if rows { Some(col) } else { edit.index(col) };
            let Some(nc) = new_col else {
                kept = false;
                if out.last().is_some_and(|m| m.rt == CELL_META) {
                    out.pop();
                }
                if let Some(b) = arrays.iter().find(|b| b.anchored_at(row, col)) {
                    if edit.index(b.range.3).is_some() {
                        return Err(fail("an array formula".into()));
                    }
                }
                continue;
            };
            kept = true;
            if is_short(r.rt) {
                let mut long = nc.to_le_bytes().to_vec();
                long.extend_from_slice(&r.body);
                r = Rec::new(r.rt - 0x0B, long);
            } else if nc != col {
                put_u32(r.body_mut(), 0, nc);
            }
            if let Some((a, cce)) = cell_rgce(r.rt, &r.body) {
                let body = formula_body(
                    &r.body,
                    a,
                    cce,
                    (row, col),
                    edit,
                    scope,
                    &shared,
                    &arrays,
                    fail,
                )?;
                if body != r.body {
                    *r.body_mut() = body;
                }
            }
            out.push(r);
            continue;
        }
        match r.rt {
            rt::SHR_FMLA => continue,
            rt::ARR_FMLA if in_data => {
                if !kept {
                    continue;
                }
                let (r1, r2, c1, c2) = rfx(&r.body);
                let (lo, hi, lo_at, hi_at) = if rows {
                    (r1, r2, 0, 4)
                } else {
                    (c1, c2, 8, 12)
                };
                let inside = if edit.insert {
                    edit.at > lo && edit.at <= hi
                } else {
                    edit.at <= hi && edit.at + edit.n > lo
                };
                let (Some(nlo), Some(nhi), false) = (edit.index(lo), edit.index(hi), inside) else {
                    return Err(fail("an array formula".into()));
                };
                let body = r.body_mut();
                put_u32(body, lo_at, nlo);
                put_u32(body, hi_at, nhi);
                if let Some((a, cce)) = block_rgce(body, true) {
                    if let Some(new) = shift::shift(&body[a..a + cce], scope).map_err(fail)? {
                        body[a..a + cce].copy_from_slice(&new);
                    }
                }
            }
            _ if in_data && !kept => continue,
            rt::WS_DIM => {
                let (r1, r2, c1, c2) = rfx(&r.body);
                let (lo, hi, lo_at, hi_at) = if rows {
                    (r1, r2, 0, 4)
                } else {
                    (c1, c2, 8, 12)
                };
                let (nlo, nhi) = edit
                    .span(lo, hi)
                    .unwrap_or((lo.min(edit.at), lo.min(edit.at)));
                if (nlo, nhi) != (lo, hi) {
                    let body = r.body_mut();
                    put_u32(body, lo_at, nlo);
                    put_u32(body, hi_at, nhi);
                }
            }
            rt::BEGIN_COL_INFOS => cols_open = Some(out.len()),
            rt::END_COL_INFOS => {
                if cols_open.take() == Some(out.len()) {
                    // Every column record went: the block goes too.
                    out.pop();
                    continue;
                }
            }
            rt::COL_INFO if !rows => {
                let (a, z) = (u32_at(&r.body, 0), u32_at(&r.body, 4).min(16_383));
                let Some((na, nz)) = edit.span(a, z) else {
                    continue;
                };
                if (na, nz) != (a, u32_at(&r.body, 4)) {
                    let body = r.body_mut();
                    put_u32(body, 0, na);
                    put_u32(body, 4, nz);
                }
            }
            t if ranges::is_ranged(t) && !in_data => {
                let Some(old) = ranges::of(t, &r.body) else {
                    return Err(fail(blocker(t)));
                };
                let new = ranges::moved(&old, edit);
                if new.is_empty() {
                    if t == HLINK {
                        // Every linked cell is deleted: the link goes with them.
                        continue;
                    }
                    return Err(fail(format!("{} on deleted cells only", blocker(t))));
                }
                if new != old {
                    let body = ranges::with_ranges(t, &r.body, &new);
                    *r.body_mut() = body;
                }
            }
            rt::BEGIN_MERGE_CELLS => merges = 0,
            rt::MERGE_CELL => {
                let (r1, r2, c1, c2) = rfx(&r.body);
                let (lo, hi, lo_at, hi_at) = if rows {
                    (r1, r2, 0, 4)
                } else {
                    (c1, c2, 8, 12)
                };
                let Some((nlo, nhi)) = edit.span(lo, hi) else {
                    continue;
                };
                let one = if rows {
                    nlo == nhi && c1 == c2
                } else {
                    nlo == nhi && r1 == r2
                };
                if one {
                    continue;
                }
                if (nlo, nhi) != (lo, hi) {
                    let body = r.body_mut();
                    put_u32(body, lo_at, nlo);
                    put_u32(body, hi_at, nhi);
                }
                merges += 1;
            }
            rt::END_MERGE_CELLS => {
                let begin = out
                    .iter()
                    .rposition(|x| x.rt == rt::BEGIN_MERGE_CELLS)
                    .unwrap_or(0);
                if merges == 0 {
                    out.truncate(begin);
                    continue;
                }
                if u32_at(&out[begin].body, 0) != merges {
                    let b = out[begin].body_mut();
                    if b.len() >= 4 {
                        put_u32(b, 0, merges);
                    }
                }
            }
            _ => {}
        }
        out.push(r);
    }
    if !rows {
        respan(&mut out);
    }
    Ok(out)
}

/// Fresh column spans on every row header, after cells moved between columns.
fn respan(recs: &mut [Rec]) {
    let mut hdr: Option<usize> = None;
    let mut cols: Vec<u32> = Vec::new();
    let fix = |recs: &mut [Rec], hdr: Option<usize>, cols: &mut Vec<u32>| {
        if let Some(h) = hdr {
            let body = super::sheet_out::with_spans(&recs[h].body, cols);
            if body != recs[h].body {
                *recs[h].body_mut() = body;
            }
        }
        cols.clear();
    };
    for i in 0..recs.len() {
        match recs[i].rt {
            rt::ROW_HDR => {
                fix(recs, hdr, &mut cols);
                hdr = Some(i);
            }
            rt::END_SHEET_DATA => {
                fix(recs, hdr, &mut cols);
                hdr = None;
            }
            t if is_cell(t) && hdr.is_some() => cols.push(u32_at(&recs[i].body, 0)),
            _ => {}
        }
    }
}

/// A formula cell body after the edit: a shared formula is unshared into the cell (from its
/// old position `base`), an array member's anchor moves, and references move.
#[allow(clippy::too_many_arguments)]
fn formula_body(
    body: &[u8],
    a: usize,
    cce: usize,
    base: (u32, u32),
    edit: &Edit,
    scope: &Scope,
    shared: &[Block],
    arrays: &[Block],
    fail: &dyn Fn(String) -> SaveError,
) -> Result<Vec<u8>, SaveError> {
    let rgce = &body[a..a + cce];
    let mut extra = rgcb_of(body, a + cce);
    let rgcb = extra.get(4..).unwrap_or_default().to_vec();
    let tokens = match super::ptg12::exp_target(rgce, &rgcb) {
        Some((ar, ac)) => {
            if let Some(s) = shared.iter().find(|s| s.anchored_at(ar, ac)) {
                extra = s.extra.clone();
                let col = u16::try_from(base.1).map_err(|_| fail("a shared formula".into()))?;
                let abs = shift::unshare(&s.tokens, (base.0, col), Biff::V12).map_err(fail)?;
                shift::shift(&abs, scope).map_err(fail)?.unwrap_or(abs)
            } else if arrays.iter().any(|b| b.anchored_at(ar, ac)) {
                let (mut r, mut c) = (ar, ac);
                let moved = if edit.axis == Axis::Row {
                    edit.index(r).map(|v| r = v)
                } else {
                    edit.index(c).map(|v| c = v)
                };
                moved.ok_or_else(|| fail("an array formula".into()))?;
                let mut t = rgce.to_vec();
                put_u32(&mut t, 1, r);
                if extra.len() >= 8 {
                    put_u32(&mut extra, 4, c);
                }
                t
            } else {
                rgce.to_vec()
            }
        }
        None => shift::shift(rgce, scope)
            .map_err(fail)?
            .unwrap_or_else(|| rgce.to_vec()),
    };
    let mut out = body[..a - 4].to_vec();
    out.extend((tokens.len() as u32).to_le_bytes());
    out.extend(tokens);
    out.extend(extra);
    Ok(out)
}
