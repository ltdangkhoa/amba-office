//! The `.xlsb` save gate: checks a package written by [`super::save`] before it replaces the
//! original. The OOXML gate has already checked the edit on the xlsx twin; this gate checks
//! the binary that carries it:
//!
//! 1. **Package**: the same entries in the same order; every part other than the worksheets,
//!    the shared strings and the styles is byte-identical. A structural save (rows, columns,
//!    sheets) may also rewrite the workbook part, its relationships and the content types,
//!    add the parts of new sheets, and remove those of deleted sheets and the calculation
//!    chain, and change pivot table and cache definition parts only by the positions the
//!    steps move (the table's location, the cache source; [`super::pivots_out::gate`]);
//!    every other part stays byte-identical.
//! 2. **Records**: each changed part has sound record framing and BEGIN/END nesting, and
//!    its record families in the order [MS-XLSB] gives (unless the original was not).
//! 3. **Ledger**: each changed part keeps every record the converter does not read
//!    (hyperlinks, comment anchors, extensions, ...) with the same counts, and the cell
//!    ranges of hyperlinks, filters, conditional formats and validations follow the row and
//!    column edits (a link on deleted cells only may go); fonts, fills,
//!    borders, number formats and cell formats are only appended to.
//!    After a hyperlink edit, the sheet's relationships may change only by external
//!    hyperlink targets, and the output converted again shows the twin's links on every
//!    sheet. A sheet's comments part, VML drawing (outside its note shapes), relationships
//!    and the content types may change only by notes; the output converted again shows the
//!    twin's notes (cell, author, text) on every sheet, and under row or column edits the
//!    comment anchors and note boxes follow their cells. Threaded comments and persons parts
//!    of the noted sheets may be replaced, added or removed (well-formed, with the right
//!    root), the workbook's relationships may gain the persons one, and the output converted
//!    again shows the twin's threads (entries and resolved state) on every sheet.
//! 4. **Round trip**: the output converted again shows the edited twin: every cell's value,
//!    formula and style on every sheet (an edited formula compared as compiled tokens), the
//!    new cell formats, column widths, row heights, frozen panes and merges, and the sheet
//!    states the save does not write (`xls::marks`: visibility, tab colour, conditional
//!    formats and validations).
//! 5. **Independent reader**: calamine reads the edited cells with the same values, and the
//!    edited formulas with the same functions and operators. After a structural edit it also
//!    reads the sheets in the twin's order and every formula of every sheet (the shifted
//!    ones) with the same functions, operators and `#REF!` errors.

use std::collections::BTreeMap;
use std::io::Cursor;

use calamine::{Data, DataType as _, Reader, Xlsb};

use crate::verifier::refs::{self, RefEdit};
use crate::verifier::wellformed;

use super::links_out;
use super::notes_out;
use super::objects_out;
use super::pivots_out;
use super::ranges;
use super::records::{self, rt};
use super::save::{compile_for, entries};
use super::structure::CELL_META;
use crate::gate_bin::BinReport;
use crate::xls::compile::Biff;
use crate::xls::layout_out as lo;
use crate::xls::shift::{Axis, Edit};
use crate::xlsx::read::{Formulas, Value, Workbook};
use crate::xlsx::scope::{EditScope, Step};
use crate::xlsx::style_table::{CellStyle, Pattern, StyleTable};

#[path = "gate_formulas.rs"]
mod formulas;
#[path = "gate_notes.rs"]
mod links_notes;
use formulas::*;
use links_notes::*;

/// Checks `out`, the `.xlsb` saved from `original` with the edit `edited_xlsx`/`scope`.
pub fn verify_save(
    original: &[u8],
    edited_xlsx: &[u8],
    out: &[u8],
    scope: &EditScope,
) -> BinReport {
    let mut r = BinReport::default();
    let linked = linked_parts(original, edited_xlsx, scope);
    let noted = noted_entries(original, out, scope);
    match (entries(original), entries(out)) {
        (Ok(a), Ok(b)) => package(original, out, &a, &b, scope, (&linked, &noted), &mut r),
        (_, Err(e)) | (Err(e), _) => r.fail(format!("package: {e}")),
    }
    if !super::save::is_structural(scope) {
        links_shown(out, edited_xlsx, &mut r);
    }
    notes_shown(out, edited_xlsx, &mut r);
    super::threads::threads_shown(out, edited_xlsx, &mut r);
    notes_follow(original, out, scope, &mut r);
    for p in pivots_out::gate(original, out, scope) {
        r.fail(p);
    }
    round_trip(out, edited_xlsx, scope, &mut r);
    crate::gate_bin::guard_calamine(
        &mut r,
        || Xlsb::new(Cursor::new(original.to_vec())).is_ok(),
        |r| calamine_check(original, edited_xlsx, out, scope, r),
    );
    r.done()
}

/// The parts a save may re-encode.
fn owned(original: &[u8]) -> Vec<String> {
    let Ok(p) = super::convert::parts(original) else {
        return Vec::new();
    };
    p.sheets
        .into_iter()
        .filter_map(|s| s.1)
        .chain(p.sst)
        .chain(p.styles)
        .collect()
}

/// Entries a structural save may change, add or remove besides the owned parts: the
/// workbook part, its relationships, the content types and the calculation chain.
fn structural_entry(name: &str) -> bool {
    name == "[Content_Types].xml"
        || name.ends_with("workbook.bin")
        || name.ends_with("workbook.bin.rels")
        || name.ends_with("calcChain.bin")
}

/// `a` as a save must leave it, besides its edit: the binary index of each sheet part the
/// save re-encoded or removed is gone, with its relationship and content type (Excel
/// rebuilds it). An index left beside its re-encoded sheet is stale: it fails `r`.
fn without_stale_indexes(
    original: &[u8],
    a: &[(String, Vec<u8>)],
    b: &[(String, Vec<u8>)],
    r: &mut BinReport,
) -> Vec<(String, Vec<u8>)> {
    let get = |v: &[(String, Vec<u8>)], n: &str| v.iter().find(|e| e.0 == n).map(|e| e.1.clone());
    let Ok(mut pkg) = super::convert::Package::open(original) else {
        return a.to_vec();
    };
    let mut stale = Vec::new();
    for sheet in owned(original).iter().filter(|p| p.ends_with(".bin")) {
        let rels = pkg.rels(sheet).unwrap_or_default();
        let Some(index) = rels.into_iter().find(|r| objects_out::is_index_type(&r.1)) else {
            continue;
        };
        if get(a, sheet) == get(b, sheet) {
            continue;
        }
        if get(b, &index.2).is_some() {
            r.fail(format!(
                "package: {} is the stale binary index of the re-encoded {sheet}",
                index.2
            ));
        }
        stale.push((crate::verifier::package::rels_path(sheet), index.2));
    }
    let mut out = a.to_vec();
    for (rels_part, index) in &stale {
        out.retain(|e| &e.0 != index);
        for (name, data) in out.iter_mut() {
            let text = String::from_utf8_lossy(data).into_owned();
            if name == rels_part {
                if let Some(t) = objects_out::without_index_rel(&text) {
                    *data = t.into_bytes();
                }
            } else if name == "[Content_Types].xml" {
                *data = objects_out::without_index_type(&text, index).into_bytes();
            }
        }
    }
    out
}

fn package(
    original: &[u8],
    out: &[u8],
    a: &[(String, Vec<u8>)],
    b: &[(String, Vec<u8>)],
    scope: &EditScope,
    (linked, noted): (&[String], &[String]),
    r: &mut BinReport,
) {
    let structural = super::save::is_structural(scope);
    let a = &without_stale_indexes(original, a, b, r);
    let before_names: Vec<&String> = a.iter().map(|e| &e.0).collect();
    let names = |v: &[(String, Vec<u8>)]| {
        v.iter()
            .map(|e| e.0.clone())
            .filter(|n| !is_linked_rels(n, linked))
            .filter(|n| before_names.contains(&n) || !noted.contains(n))
            .filter(|n| !(noted.contains(n) && super::threads::is_thread_entry(n)))
            .collect::<Vec<_>>()
    };
    if !structural && names(a) != names(b) {
        r.fail("package: the entries changed");
        return;
    }
    let (owned, owned_out) = (owned(original), owned(out));
    let edits = part_edits(original, scope);
    let object_edits = object_edits(original, scope, &edits);
    let after: BTreeMap<&str, &[u8]> = b.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    let before: BTreeMap<&str, &[u8]> = a.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    for (name, new) in b.iter().filter(|e| wellformed::is_xml_part(&e.0)) {
        let old = before.get(name.as_str()).copied();
        if let Err(e) = wellformed::no_new_characters(new, old) {
            r.fail(format!("package: {name}: {e}"));
        }
    }
    // A structural save adds new sheets and removes deleted ones (with their rels).
    for (name, _) in b.iter().filter(|e| !before.contains_key(e.0.as_str())) {
        if noted.contains(name) {
            if let Some(why) = note_part(name, None, after[name.as_str()]) {
                r.fail(format!("notes: {name}: {why}"));
            }
        } else if is_linked_rels(name, linked) {
            if !only_link_rels(None, after[name.as_str()]) {
                r.fail(format!("package: {name} holds more than hyperlink targets"));
            }
        } else if !owned_out.contains(name) {
            r.fail(format!("package: {name} was added"));
        } else if let Err(e) = records::all(after[name.as_str()]) {
            r.fail(format!("records: {name}: {e}"));
        } else if let Some(why) = super::order::out_of_order(after[name.as_str()]) {
            r.fail(format!("records: {name}: out of order, {why}"));
        }
    }
    for (name, _) in a.iter().filter(|e| !after.contains_key(e.0.as_str())) {
        let sheet_rels = name.ends_with(".bin.rels")
            && owned
                .iter()
                .any(|p| name.ends_with(&format!("{}.rels", p.rsplit('/').next().unwrap_or(p))));
        let gone = (owned.contains(name) && !owned_out.contains(name))
            || (noted.contains(name) && super::threads::is_thread_entry(name));
        if !(gone || sheet_rels || name.ends_with("calcChain.bin")) {
            r.fail(format!("package: {name} went missing"));
        }
    }
    for (name, x) in a {
        let Some(&y) = after.get(name.as_str()) else {
            continue;
        };
        if let Some(e) = edits.get(name) {
            ranges_follow(name, x, y, e, r);
        }
        // Drawings, charts and tables are checked even unchanged: they may have had to move.
        if structural {
            if let Some(Err(e)) = object_follows(name, x, y, &object_edits) {
                r.fail(format!("objects: {name}: {e}"));
                continue;
            }
        }
        if x.as_slice() == y || (structural && pivots_out::is_pivot_part(name)) {
            continue;
        }
        let xml = name.ends_with(".xml") || name.ends_with(".rels");
        if structural && structural_entry(name) && xml {
            continue;
        }
        if noted.contains(name) {
            if let Some(why) = note_part(name, Some(x), y) {
                r.fail(format!("notes: {name}: {why}"));
            }
            continue;
        }
        if is_linked_rels(name, linked) {
            if !only_link_rels(Some(x), y) {
                r.fail(format!(
                    "package: {name} changed beyond its hyperlink targets"
                ));
            }
            continue;
        }
        if structural {
            if object_follows(name, x, y, &object_edits).is_some() {
                continue;
            }
            if name.ends_with(".bin.rels") && only_rels_of(Some(x), y, false) {
                continue;
            }
        }
        if !owned.contains(name) && !(structural && structural_entry(name)) {
            r.fail(format!("package: {name} changed"));
            continue;
        }
        if let Err(e) = records::all(y) {
            r.fail(format!("records: {name}: {e}"));
            continue;
        }
        if let (None, Some(why)) = (super::order::out_of_order(x), super::order::out_of_order(y)) {
            r.fail(format!("records: {name}: out of order, {why}"));
        }
        // Under row or column edits, ranged records are checked by `ranges_follow`.
        let moving = edits.contains_key(name);
        let relinked = linked.contains(name);
        let renoted = noted.contains(&crate::verifier::package::rels_path(name));
        let counts = |data: &[u8]| {
            super::ledger(name, data).map(|l| {
                l.into_iter()
                    .filter(|(k, _)| !(moving && ranges::is_ranged(k.1)))
                    .filter(|(k, _)| !(moving && k.1 == CELL_META))
                    .filter(|(k, _)| !(relinked && k.1 == rt::HLINK))
                    .filter(|(k, _)| !(renoted && k.1 == notes_out::LEGACY_DRAWING))
                    .map(|(k, v)| (k, v.len()))
                    .collect::<BTreeMap<_, _>>()
            })
        };
        if moving {
            if let Some(why) = metas_misplaced(x, y) {
                r.fail(format!("records: {name}: {why}"));
            }
        }
        match (counts(x), counts(y)) {
            (Ok(p), Ok(q)) if p == q => {}
            (Ok(p), Ok(q)) if moving && descents_dropped(&p, &q) => {}
            (Ok(_), Ok(_)) => r.fail(format!(
                "ledger: opaque records of {name} changed or went missing"
            )),
            (_, Err(e)) | (Err(e), _) => r.fail(format!("records: {name}: {e}")),
        }
        if !appended_only(x, y) {
            r.fail(format!(
                "ledger: an existing style record of {name} changed"
            ));
        }
    }
}

/// Why the cell metadata records of a moved sheet are wrong, if they are: one not right
/// before a cell record, or more than before (they go only with deleted cells).
fn metas_misplaced(before: &[u8], after: &[u8]) -> Option<String> {
    let kinds = |b: &[u8]| -> Option<Vec<u16>> {
        Some(records::all(b).ok()?.iter().map(|r| r.rt).collect())
    };
    let (a, b) = (kinds(before)?, kinds(after)?);
    let count = |v: &[u16]| v.iter().filter(|&&t| t == CELL_META).count();
    if count(&b) > count(&a) {
        return Some("cell metadata was added".into());
    }
    let lone = b
        .windows(2)
        .any(|w| w[0] == CELL_META && !matches!(w[1], 0x0001..=0x0012 | 0x003E));
    (lone || b.last() == Some(&CELL_META)).then(|| "cell metadata without its cell".into())
}

/// Whether ledger counts `q` are `p` less whole row descent blocks (BrtACBegin, BrtRwDescent,
/// BrtACEnd), which go with deleted rows.
fn descents_dropped<K: Ord>(
    p: &BTreeMap<(K, u16, [u8; 32]), usize>,
    q: &BTreeMap<(K, u16, [u8; 32]), usize>,
) -> bool {
    const BLOCK: [u16; 3] = [0x0025, 0x0400, 0x0026];
    let mut dropped = [0usize; 3];
    for (k, &n) in p {
        let m = q.get(k).copied().unwrap_or(0);
        match BLOCK.iter().position(|&t| t == k.1) {
            Some(i) if m <= n => dropped[i] += n - m,
            _ if m == n => {}
            _ => return false,
        }
    }
    // BrtACBegin/End are opaque only where the converter does not know them.
    let counted = |t: u16| p.keys().any(|k| k.1 == t);
    let paired = [0, 2]
        .iter()
        .all(|&i| dropped[i] == dropped[1] || !counted(BLOCK[i]));
    q.keys().all(|k| p.contains_key(k)) && paired
}

/// The row and column edits of `scope` on each worksheet part of `original`, in order.
fn part_edits(original: &[u8], scope: &EditScope) -> BTreeMap<String, Vec<Edit>> {
    let mut out: BTreeMap<String, Vec<Edit>> = BTreeMap::new();
    let Ok(p) = super::convert::parts(original) else {
        return out;
    };
    let mut sheets: Vec<(String, Option<String>)> = p.sheets;
    for step in &scope.steps {
        let (sheet, axis, at, n, insert) = match step {
            Step::AddSheet(name) => {
                sheets.push((name.clone(), None));
                continue;
            }
            Step::Edit(RefEdit::Rename { from, to }) => {
                sheets
                    .iter_mut()
                    .filter(|s| &s.0 == from)
                    .for_each(|s| s.0 = to.clone());
                continue;
            }
            Step::Edit(RefEdit::DeleteSheet { name }) => {
                sheets.retain(|s| &s.0 != name);
                continue;
            }
            Step::Edit(RefEdit::Insert { sheet, axis, at, n }) => (sheet, axis, at, n, true),
            Step::Edit(RefEdit::Delete { sheet, axis, at, n }) => (sheet, axis, at, n, false),
            Step::Edit(_) => continue,
        };
        let Some((_, Some(part))) = sheets.iter().find(|s| &s.0 == sheet) else {
            continue;
        };
        out.entry(part.clone()).or_default().push(Edit {
            sheet: 0,
            axis: if *axis == refs::Axis::Row {
                Axis::Row
            } else {
                Axis::Col
            },
            at: *at,
            n: *n,
            insert,
            biff: Biff::V12,
        });
    }
    out
}

/// The row and column edits each drawing and table part follows (those of its sheet), and
/// under `"charts"` every row and column edit of the batch.
fn object_edits(
    original: &[u8],
    scope: &EditScope,
    edits: &BTreeMap<String, Vec<Edit>>,
) -> BTreeMap<String, Vec<RefEdit>> {
    let mut out = BTreeMap::new();
    let Ok(mut pkg) = super::convert::Package::open(original) else {
        return out;
    };
    for (part, list) in edits {
        let steps: Vec<RefEdit> = list
            .iter()
            .map(|e| {
                let (sheet, axis) = (
                    String::new(),
                    match e.axis {
                        Axis::Row => refs::Axis::Row,
                        Axis::Col => refs::Axis::Col,
                    },
                );
                let (at, n) = (e.at, e.n);
                if e.insert {
                    RefEdit::Insert { sheet, axis, at, n }
                } else {
                    RefEdit::Delete { sheet, axis, at, n }
                }
            })
            .collect();
        for (_, kind, target) in pkg.rels(part).unwrap_or_default() {
            if kind.ends_with("/drawing") || kind.ends_with("/table") {
                out.insert(target, steps.clone());
            }
        }
    }
    let all = scope
        .steps
        .iter()
        .filter_map(|s| match s {
            Step::Edit(e @ (RefEdit::Insert { .. } | RefEdit::Delete { .. })) => Some(e.clone()),
            _ => None,
        })
        .collect();
    out.insert("charts".into(), all);
    out
}

/// Whether a changed drawing, chart or table part moved only as its cells did; `None`
/// for other parts.
fn object_follows(
    name: &str,
    before: &[u8],
    after: &[u8],
    edits: &BTreeMap<String, Vec<RefEdit>>,
) -> Option<Result<(), String>> {
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    if name.starts_with("xl/charts/") && name.ends_with(".xml") {
        let all = edits.get("charts")?;
        return Some(objects_out::chart_follows(&text(before), &text(after), all));
    }
    let list = edits.get(name)?;
    if name.ends_with(".xml") {
        Some(objects_out::anchors_follow(
            &text(before),
            &text(after),
            list,
        ))
    } else {
        Some(objects_out::table_follows(before, after, list))
    }
}

/// The ranges of the opaque records of `before` (hyperlinks, filters, conditional formats,
/// validations, comments) moved by `edits` must be those of `after`; a record whose cells
/// are all deleted may go.
fn ranges_follow(name: &str, before: &[u8], after: &[u8], edits: &[Edit], r: &mut BinReport) {
    type Key = (u16, Vec<u8>, Vec<ranges::Rfx>);
    let list = |data: &[u8], moved: bool| -> Option<Vec<Key>> {
        let mut out = Vec::new();
        for rec in records::all(data).ok()? {
            let body = &data[rec.body.clone()];
            let Some(mut v) = ranges::of(rec.rt, body) else {
                continue;
            };
            if moved {
                for e in edits {
                    v = ranges::moved(&v, e);
                }
                if v.is_empty() {
                    continue;
                }
            }
            out.push((rec.rt, ranges::masked(rec.rt, body), v));
        }
        out.sort();
        Some(out)
    };
    if list(before, true) != list(after, false) {
        r.fail(format!(
            "ranges: links, notes, filters or rules of {name} did not follow the rows and columns"
        ));
    }
}

/// Each style list of `after` starts with the records of `before`, unchanged.
fn appended_only(before: &[u8], after: &[u8]) -> bool {
    let list = |data: &[u8], t: u16| -> Vec<Vec<u8>> {
        records::Records::new(data)
            .filter_map(Result::ok)
            .filter(|rec| rec.rt == t)
            .map(|rec| data[rec.body.clone()].to_vec())
            .collect()
    };
    [
        rt::FONT,
        rt::FILL,
        rt::BORDER,
        rt::FMT,
        rt::XF,
        rt::SST_ITEM,
    ]
    .iter()
    .all(|&t| list(after, t).starts_with(&list(before, t)))
}

fn same_value(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y || (x.is_nan() && y.is_nan()),
        (Value::DateTime(x), Value::DateTime(y)) => x.serial == y.serial,
        (Value::DateTime(x), Value::Number(y)) | (Value::Number(y), Value::DateTime(x)) => {
            x.serial == *y
        }
        _ => a == b,
    }
}

fn round_trip(out: &[u8], edited_xlsx: &[u8], scope: &EditScope, r: &mut BinReport) {
    let converted = match super::convert(out) {
        Ok(c) => c.xlsx,
        Err(e) => return r.fail(format!("round trip: {e}")),
    };
    if let Some(p) = crate::xls::marks::round_trip(&converted, edited_xlsx, crate::xls::marks::XLSB)
    {
        r.fail(p);
    }
    let (Ok(back), Ok(twin)) = (
        Workbook::from_bytes(converted.clone()),
        Workbook::from_bytes(edited_xlsx.to_vec()),
    ) else {
        return r.fail("round trip: cannot read the workbooks");
    };
    if back.sheet_names() != twin.sheet_names() {
        r.fail("round trip: the sheets differ in name or order");
    }
    let book = super::convert::parts(out)
        .ok()
        .and_then(|p| super::convert::formula_book(&p.book).ok());
    for (i, name) in twin.sheet_names().iter().enumerate() {
        let (Ok(a), Ok(b)) = (
            twin.sheet(name, Formulas::Cached),
            back.sheet(name, Formulas::Cached),
        ) else {
            r.fail(format!("round trip: sheet {name} is missing"));
            continue;
        };
        let declared = scope.cells.get(name);
        let mut seen = 0usize;
        for c in a.cells() {
            let at = crate::xls::a1(c.row, c.col);
            let Some(d) = b.cell(c.row, c.col) else {
                if c.value != Value::Empty || c.style != 0 {
                    r.fail(format!("round trip: {name}!{at} is missing"));
                }
                continue;
            };
            seen += 1;
            let formula_ok = match (&c.formula, &d.formula) {
                (None, None) => true,
                (Some(x), Some(y)) if x == y => true,
                (Some(x), Some(y)) if declared.is_some_and(|s| s.contains(&(c.row, c.col))) => {
                    match &book {
                        Some((bk, names)) => {
                            compile_for(bk, names, i, x).ok() == compile_for(bk, names, i, y).ok()
                        }
                        None => false,
                    }
                }
                _ => false,
            };
            if !formula_ok || !same_value(&c.value, &d.value) || c.style != d.style {
                r.fail(format!("round trip: {name}!{at} differs"));
            }
        }
        let extra = b
            .cells()
            .filter(|d| d.value != Value::Empty || d.style != 0)
            .count();
        if extra > seen {
            r.fail(format!(
                "round trip: {name} has cells the edit does not have"
            ));
        }
        let entry = twin.sheets().get(i).and_then(|e| e.part.clone());
        let entry_back = back.sheets().get(i).and_then(|e| e.part.clone());
        let layout = lo::diff(
            &lo::of_sheet(edited_xlsx, entry.as_deref()),
            &lo::of_sheet(&converted, entry_back.as_deref()),
            lo::Grid::Xlsb,
        );
        if !matches!(layout, Ok(ref c) if c.is_empty()) {
            r.fail(format!(
                "round trip: column widths or formats, row heights or formats, default sizes or panes of {name} differ"
            ));
        }
        if lo::merges_of(&twin, name) != lo::merges_of(&back, name) {
            r.fail(format!("round trip: merged cells of {name} differ"));
        }
    }
    styles(edited_xlsx, &converted, r);
}

/// The twin's cell formats as the saved file keeps them.
fn styles(edited_xlsx: &[u8], converted: &[u8], r: &mut BinReport) {
    use crate::numfmt::Locale;
    let (Ok(saved), Ok(twin)) = (
        StyleTable::from_xlsx(converted, Locale::EnUs),
        StyleTable::from_xlsx(edited_xlsx, Locale::EnUs),
    ) else {
        return r.fail("styles: cannot read the cell formats");
    };
    let edges = |s: &CellStyle| {
        let b = &s.border;
        [b.left, b.right, b.top, b.bottom, b.diagonal]
            .map(|e| (e.style, e.color.filter(|_| e.style as u8 != 0)))
    };
    let fill = |s: &CellStyle| {
        (
            s.fill.pattern,
            s.fill.fg.filter(|_| s.fill.pattern != Pattern::None),
        )
    };
    let font = |s: &CellStyle| {
        let f = &s.font;
        (
            f.name.clone(),
            f.size,
            f.bold,
            f.italic,
            f.underline,
            f.strike,
            f.color,
            f.vert_align,
        )
    };
    for n in 0..twin.styles.len().min(saved.styles.len()) {
        let (a, b) = (&saved.styles[n], &twin.styles[n]);
        if font(a) != font(b)
            || fill(a) != fill(b)
            || edges(a) != edges(b)
            || a.alignment != b.alignment
            || a.num_fmt.code != b.num_fmt.code
        {
            r.fail(format!("styles: cell format {n} is not kept as written"));
        }
    }
}
