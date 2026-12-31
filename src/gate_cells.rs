//! Scoped verification gate of a cell edit spliced into a worksheet
//! ([`crate::xlsx::cell_patch`]), like [`crate::gate_sizes`] for resizes.
//!
//! The full gate ([`crate::gate::verify_xlsx_edit`]) loads both workbooks into the verifier
//! model, seconds on a sheet of 200,000 rows. A `set_cells` batch may change only the
//! written cells, the cached values of formulas, the shared strings and formats it adds,
//! and what the engine does on every worksheet edit, so this gate checks exactly that,
//! independently of the code that wrote it:
//! - **package**: same entries in the same order, the calculation chain alone may go (with
//!   its relationship and content type); every other entry is byte-identical except the
//!   sheet (it inflates to the declared XML), the shared strings and the styles (only
//!   added to: every original item keeps its place and content), and the workbook part
//!   (only `calcPr` may change, to `fullCalcOnLoad="1"`);
//! - **sheet**: the head is unchanged but for the `<dimension>` grown to cover the written
//!   cells, the tail is unchanged; rows keep their start tags, no row or cell goes away;
//!   a cell that changed is a written cell or a declared recalculated formula, a new cell
//!   or row holds only written cells;
//! - **written cells**: each holds what the ops ask (number, logical, text through the
//!   shared strings, formula, empty) with a format index the styles have;
//! - **recalculated cells**: only their cached value (`<v>`), its type (`t`) and the mark of a value
//!   that is kept (`ca="1"` on `<f>`) changed.
//!
//! The declared cells whose value or formula changed are reported in
//! [`GateReport::changed_cells`], as the full gate reports them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Cursor, Read};

use serde_json::Value;
use zip::ZipArchive;

use crate::gate::{ChangedCell, GateReport};
use crate::verifier::model_xlsx::norm_formula;
use crate::verifier::refs::{self, RefEdit};
use crate::verifier::wellformed::no_new_characters;
use crate::verifier::xml::{self, El, Node};
use crate::xlsx::cell_patch::CellPatch;
use crate::xlsx::cell_scan::{self, CellLoc, RowLoc};
use crate::xlsx::ops::Op;
use crate::xlsx::size_patch::{find, find_tag, tag_end};
use crate::xml_chars::{clean, sheet_text};

const MAX_PROBLEMS: usize = 20;
const MAX_CHANGED_CELLS: usize = 2_000;

/// The written cells and what each must hold.
type Wanted = BTreeMap<(u32, u32), Expect>;

/// Shared formula masters by `si`: the master cell and its formula text.
type Masters = HashMap<Vec<u8>, ((u32, u32), String)>;

/// What a written cell must hold.
#[derive(Debug, Clone, PartialEq)]
enum Expect {
    Number(f64),
    Bool(bool),
    Text(String),
    Error(String),
    Formula(String),
    Blank,
}

/// The day 0 of the workbook, as a number of the 1900 system.
fn first_day(orig_zip: &[u8]) -> Result<f64, String> {
    let mut z = ZipArchive::new(Cursor::new(orig_zip)).map_err(|e| e.to_string())?;
    let at = z.index_for_name("xl/workbook.xml").ok_or("no workbook")?;
    let book = parse(&read_entry(&mut z, at)?, "xl/workbook.xml")?;
    let props = book.child("workbookPr");
    let of_1904 = props.is_some_and(|p| matches!(p.get("date1904"), Some("1" | "true")));
    Ok(if of_1904 { 1462.0 } else { 0.0 })
}

/// The last value each op batch writes per cell, as the file holds it; `Err` for a batch the
/// splice never takes.
fn expected(orig_zip: &[u8], ops: &[Op]) -> Result<(String, Wanted), String> {
    let mut sheet = None;
    let mut out = BTreeMap::new();
    for op in ops {
        let Op::SetCells {
            sheet: s, cells, ..
        } = op
        else {
            return Err("only set_cells ops are verified here".into());
        };
        if sheet.get_or_insert_with(|| s.clone()) != s {
            return Err("the ops write more than one sheet".into());
        }
        for c in cells {
            let p = refs::parse_cell(&c.cell.trim().replace('$', "").to_ascii_uppercase())
                .ok_or_else(|| format!("bad cell reference '{}'", c.cell))?;
            let e = if let Some(f) = &c.formula {
                Expect::Formula(clean(f.trim().trim_start_matches('=')).into_owned())
            } else if let Some(d) = &c.date {
                Expect::Number(crate::xlsx::cells::iso_date_serial(d)? - first_day(orig_zip)?)
            } else {
                match &c.value {
                    Some(Value::Null) | None => Expect::Blank,
                    Some(Value::Bool(b)) => Expect::Bool(*b),
                    Some(Value::Number(n)) => Expect::Number(n.as_f64().ok_or("bad number")?),
                    Some(Value::String(s)) if c.error => Expect::Error(s.clone()),
                    Some(Value::String(s)) => Expect::Text(sheet_text(s).into_owned()),
                    Some(other) => return Err(format!("unsupported value {other}")),
                }
            };
            out.insert((p.row, p.col), e);
        }
    }
    Ok((sheet.unwrap_or_default(), out))
}

/// Checks a cell splice: `orig_zip`/`out_zip` the packages, `part` the worksheet entry,
/// `orig_xml`/`out_xml` its text before and after, `ops` the batch, `recalculated` the
/// formula cells (0-based) whose cached value the splice declares it recalculated.
pub fn verify_cell_patch(
    orig_zip: &[u8],
    out_zip: &[u8],
    part: &str,
    orig_xml: &[u8],
    out_xml: &[u8],
    ops: &[Op],
    recalculated: &[(u32, u32)],
) -> GateReport {
    let sheet = (part, orig_xml, out_xml, recalculated);
    verify(orig_zip, out_zip, sheet, ops, &[])
}

/// [`verify_cell_patch`] for an edit that reached other sheets
/// ([`edit_linked_cells_fast`](crate::xlsx::cell_patch::edit_linked_cells_fast)): of those only
/// values of formulas that `patch` declares may have changed.
pub fn verify_linked_patch(
    orig_zip: &[u8],
    out_zip: &[u8],
    patch: &CellPatch,
    ops: &[Op],
) -> GateReport {
    fn of(p: &CellPatch) -> Changed<'_> {
        (&p.part, &p.orig_xml, &p.xml, &p.recalculated)
    }
    let others: Vec<Changed<'_>> = patch.others.iter().map(of).collect();
    verify(orig_zip, out_zip, of(patch), ops, &others)
}

/// A sheet that changed: its part, its text before and after, the formulas that were recalculated.
type Changed<'a> = (&'a str, &'a [u8], &'a [u8], &'a [(u32, u32)]);

fn verify(
    orig_zip: &[u8],
    out_zip: &[u8],
    (part, orig_xml, out_xml, recalculated): Changed<'_>,
    ops: &[Op],
    others: &[Changed<'_>],
) -> GateReport {
    let mut r = GateReport::default();
    let mut ctx = Ctx::default();
    match expected(orig_zip, ops) {
        Ok((sheet, want)) => {
            let held = std::thread::scope(|s| {
                let held = s.spawn(|| holds_sheet(out_zip, part, out_xml));
                let far: Vec<_> = (others.iter())
                    .map(|o| s.spawn(move || check_other(out_zip, o)))
                    .collect();
                let mut parts = vec![part];
                parts.extend(others.iter().map(|o| o.0));
                if let Err(e) = check_parts(orig_zip, out_zip, &parts, &mut r, &mut ctx) {
                    r.problems.push(format!("package: {e}"));
                }
                for (h, o) in far.into_iter().zip(others) {
                    let found = h
                        .join()
                        .unwrap_or_else(|_| Err("the check panicked".into()));
                    if let Err(e) = found {
                        r.problems.push(format!("{}: {e}", o.0));
                    }
                }
                held.join()
                    .unwrap_or_else(|_| Err("the sheet check panicked".into()))
            });
            if let Err(e) = held.and_then(|()| no_new_characters(out_xml, Some(orig_xml))) {
                r.problems.push(format!("package: {e}"));
            }
            if r.problems.is_empty() {
                let recalc: HashSet<(u32, u32)> = recalculated.iter().copied().collect();
                let mut sc = SheetCheck {
                    sheet,
                    want: &want,
                    recalc: &recalc,
                    ctx: &mut ctx,
                    problems: Vec::new(),
                    changed: Vec::new(),
                    seen: HashSet::new(),
                };
                if let Err(e) = sc.check(orig_xml, out_xml, false) {
                    sc.problems.push(e);
                } else if want.keys().any(|p| !sc.seen.contains(p)) {
                    // A written cell left byte-identical: read every row to find it.
                    sc.changed.clear();
                    if let Err(e) = sc.check(orig_xml, out_xml, true) {
                        sc.problems.push(e);
                    }
                }
                for p in want.keys() {
                    if !sc.seen.contains(p) {
                        sc.problems.push(format!(
                            "{} was written but is not in the sheet",
                            crate::xlsx::cell_name(p.0, p.1)
                        ));
                    }
                }
                r.changed_cells = std::mem::take(&mut sc.changed);
                r.problems.extend(
                    sc.problems
                        .into_iter()
                        .map(|p| format!("outside the requested change: {p}")),
                );
            }
        }
        Err(e) => r.problems.push(e),
    }
    if r.problems.len() > MAX_PROBLEMS {
        let n = r.problems.len() - MAX_PROBLEMS;
        r.problems.truncate(MAX_PROBLEMS);
        r.problems.push(format!("… {n} more"));
    }
    r.ok = r.problems.is_empty();
    r
}

/// Parts of the output the cell checks read: shared strings and the number of formats.
#[derive(Default)]
pub(crate) struct Ctx {
    sst_old: Option<Vec<u8>>,
    sst_new: Option<Vec<u8>>,
    styles_new: Option<Vec<u8>>,
    texts_old: Option<Vec<String>>,
    texts_new: Option<Vec<String>>,
    /// Byte ranges of each `<si>` item ([`si_items`]); `Some(None)`: read the table whole.
    items_old: Option<Option<Vec<std::ops::Range<usize>>>>,
    items_new: Option<Option<Vec<std::ops::Range<usize>>>>,
    xfs: Option<usize>,
}

/// The text of a shared string item, as [`sst_texts`] has it.
fn si_text(si: &El) -> String {
    si.find_all("t").iter().map(|t| t.text()).collect()
}

/// The root start tag of a shared string table `<sst ...>` (unprefixed, not empty): its
/// range and where the body ends (`</sst>`).
fn sst_frame(raw: &[u8]) -> Option<(std::ops::Range<usize>, usize)> {
    let s = find_tag(raw, b"sst", 0)?;
    let e = tag_end(raw, s)?;
    if raw[e - 2] == b'/' {
        return None;
    }
    let close = rfind(&raw[e..], b"</sst>")? + e;
    raw[close + 6..]
        .iter()
        .all(u8::is_ascii_whitespace)
        .then_some((s..e, close))
}

/// The byte range of every `<si>` item of the table, in order, when a byte scan finds them
/// exactly as the parser would: an unprefixed root, no comments, CDATA or processing
/// instructions in the body, and only `<si>` items (whose own markup holds no `<si`).
fn si_items(raw: &[u8]) -> Option<Vec<std::ops::Range<usize>>> {
    let (tag, close) = sst_frame(raw)?;
    let body = &raw[tag.end..close];
    if find(body, b"<!", 0).is_some() || find(body, b"<?", 0).is_some() {
        return None;
    }
    let mut starts = Vec::new();
    let mut i = 0;
    while let Some(j) = find_tag(body, b"si", i) {
        starts.push(tag.end + j);
        i = j + 3;
    }
    let mut out = Vec::with_capacity(starts.len());
    for (k, &st) in starts.iter().enumerate() {
        let end = starts.get(k + 1).copied().unwrap_or(close);
        // Only white space may follow the item before the next one.
        let item = &raw[st..end];
        let last = rfind(item, b"</si>")
            .map(|p| p + 5)
            .or_else(|| tag_end(item, 0).filter(|&e| item[e - 2] == b'/'))?;
        if !item[last..].iter().all(u8::is_ascii_whitespace) {
            return None;
        }
        out.push(st..st + last);
    }
    // Nothing but white space before the first item.
    let first = starts.first().copied().unwrap_or(close);
    raw[tag.end..first]
        .iter()
        .all(u8::is_ascii_whitespace)
        .then_some(out)
}

/// `new` is `old` with items added at the end: the same root start tag but for `count` and
/// `uniqueCount`, and the old body a byte prefix of the new one. `false` when that cannot be
/// seen from the bytes (the parsed comparison decides then).
fn sst_appended_bytes(old: &[u8], new: &[u8]) -> bool {
    let (Some((ta, ca)), Some((tb, cb))) = (sst_frame(old), sst_frame(new)) else {
        return false;
    };
    let attrs = |tag: &[u8]| -> Option<Vec<(String, String)>> {
        let mut x = parse(&[tag, b"</sst>"].concat(), "sst").ok()?;
        x.attrs.retain(|(k, _)| k != "count" && k != "uniqueCount");
        Some(x.attrs)
    };
    let (Some(aa), Some(ab)) = (attrs(&old[ta.clone()]), attrs(&new[tb.clone()])) else {
        return false;
    };
    aa == ab && new[tb.end..cb].starts_with(&old[ta.end..ca])
}

fn sst_texts(raw: &Option<Vec<u8>>) -> Vec<String> {
    let Some(raw) = raw else {
        return vec![];
    };
    match xml::parse(raw) {
        Ok(d) => d.root.els().map(si_text).collect(),
        Err(_) => vec![],
    }
}

impl Ctx {
    fn text(&mut self, new: bool, i: usize) -> Option<String> {
        // One item parsed from its bytes when they can be found exactly.
        let (raw, items) = if new {
            (&self.sst_new, &mut self.items_new)
        } else {
            (&self.sst_old, &mut self.items_old)
        };
        if let Some(raw) = raw {
            let items = items.get_or_insert_with(|| si_items(raw));
            if let Some(items) = items {
                let r = items.get(i)?.clone();
                if let Ok(si) = parse(&raw[r], "si") {
                    return Some(si_text(&si));
                }
            }
        }
        if new {
            if self.texts_new.is_none() {
                self.texts_new = Some(sst_texts(&self.sst_new));
            }
            self.texts_new.as_ref()?.get(i).cloned()
        } else {
            if self.texts_old.is_none() {
                self.texts_old = Some(sst_texts(&self.sst_old));
            }
            self.texts_old.as_ref()?.get(i).cloned()
        }
    }

    /// The styles part of the output.
    pub(crate) fn styles(&self) -> Option<&Vec<u8>> {
        self.styles_new.as_ref()
    }

    /// The number of cell formats (`cellXfs`) of the output.
    pub(crate) fn xf_count(&mut self) -> usize {
        if self.xfs.is_none() {
            let n = self
                .styles_new
                .as_deref()
                .and_then(|s| xml::parse(s).ok())
                .and_then(|d| d.root.child("cellXfs").map(|c| c.els().count()))
                .unwrap_or(0);
            self.xfs = Some(n);
        }
        self.xfs.unwrap_or(0)
    }
}

fn read_entry(z: &mut ZipArchive<Cursor<&[u8]>>, i: usize) -> Result<Vec<u8>, String> {
    let mut f = z.by_index(i).map_err(|e| e.to_string())?;
    let mut v = Vec::with_capacity(f.size() as usize);
    f.read_to_end(&mut v).map_err(|e| e.to_string())?;
    Ok(v)
}

fn raw_entry(
    z: &mut ZipArchive<Cursor<&[u8]>>,
    i: usize,
) -> Result<(String, Vec<u8>, u32), String> {
    let mut f = z.by_index_raw(i).map_err(|e| e.to_string())?;
    let name = f.name().map_err(|e| e.to_string())?.to_string();
    let meta = f.crc32();
    let mut v = Vec::with_capacity(f.compressed_size() as usize);
    f.read_to_end(&mut v).map_err(|e| e.to_string())?;
    Ok((name, v, meta))
}

pub(crate) fn parse(bytes: &[u8], what: &str) -> Result<El, String> {
    xml::parse(bytes)
        .map(|d| d.root)
        .map_err(|e| format!("{what} is not well-formed: {e}"))
}

pub(crate) fn ser(e: &El) -> String {
    let mut s = String::new();
    xml::write_el(e, &mut s);
    s
}

/// `b` keeps everything of `a` in place and only adds items: same name and attributes
/// (counts aside), each original child kept (recursively), new children only after them.
fn appended(a: &El, b: &El) -> bool {
    let attrs = |e: &El| -> Vec<(String, String)> {
        e.attrs
            .iter()
            .filter(|(k, _)| k != "count" && k != "uniqueCount")
            .cloned()
            .collect()
    };
    if a.name != b.name || attrs(a) != attrs(b) || b.children.len() < a.children.len() {
        return false;
    }
    a.children
        .iter()
        .zip(&b.children)
        .all(|(x, y)| match (x, y) {
            (Node::El(x), Node::El(y)) => appended(x, y),
            (Node::Text(x), Node::Text(y)) | (Node::Raw(x), Node::Raw(y)) => x == y,
            _ => false,
        })
}

/// Styles only added to: every original top-level block kept and only appended to; new
/// blocks (a first `<numFmts>`) may appear.
fn styles_added(a: &El, b: &El) -> bool {
    if a.name != b.name || a.attrs != b.attrs {
        return false;
    }
    a.els().all(|x| {
        b.els()
            .find(|y| y.name == x.name)
            .is_some_and(|y| appended(x, y))
    })
}

/// Whether the shared strings `new` keep every item of `old` in its place and content (only
/// items added at the end): by the bytes when they show it, else parsed.
pub(crate) fn sst_only_appended(old: &[u8], new: &[u8]) -> bool {
    old == new
        || sst_appended_bytes(old, new)
        || matches!((parse(old, "sst"), parse(new, "sst")), (Ok(a), Ok(b)) if appended(&a, &b))
}

/// Whether the styles `new` keep every block of `old` and only add to them.
pub(crate) fn styles_only_added(old: &[u8], new: &[u8]) -> bool {
    old == new
        || matches!((parse(old, "styles"), parse(new, "styles")), (Ok(a), Ok(b)) if styles_added(&a, &b))
}

/// `root` without the children `drop` matches.
fn without(root: &El, drop: impl Fn(&El) -> bool) -> El {
    let mut r = root.clone();
    r.children.retain(|n| !matches!(n, Node::El(e) if drop(e)));
    r
}

/// The sheet entry of `out` inflates to `xml`.
pub(crate) fn holds_sheet(out: &[u8], part: &str, xml: &[u8]) -> Result<(), String> {
    let mut z = ZipArchive::new(Cursor::new(out)).map_err(|e| e.to_string())?;
    let i = z
        .index_for_name(part)
        .ok_or_else(|| format!("{part} is missing"))?;
    let got = read_entry(&mut z, i).map_err(|e| format!("{part} does not inflate: {e}"))?;
    if got != xml {
        return Err(format!("{part} does not hold the patched sheet"));
    }
    Ok(())
}

/// The package check of the module docs; the sheet's own content is [`holds_sheet`]'s part.
pub(crate) fn check_package(
    orig: &[u8],
    out: &[u8],
    part: &str,
    r: &mut GateReport,
    ctx: &mut Ctx,
) -> Result<(), String> {
    check_parts(orig, out, &[part], r, ctx)
}

/// A sheet the ops do not write: it holds what it is said to, and only the values of its
/// recalculated formulas changed.
fn check_other(out_zip: &[u8], o: &Changed<'_>) -> Result<(), String> {
    let (part, orig_xml, out_xml, recalculated) = *o;
    holds_sheet(out_zip, part, out_xml)?;
    no_new_characters(out_xml, Some(orig_xml))?;
    let recalc: HashSet<(u32, u32)> = recalculated.iter().copied().collect();
    let mut sc = SheetCheck {
        sheet: String::new(),
        want: &Wanted::new(),
        recalc: &recalc,
        ctx: &mut Ctx::default(),
        problems: Vec::new(),
        changed: Vec::new(),
        seen: HashSet::new(),
    };
    sc.check(orig_xml, out_xml, false)?;
    match sc.problems.first() {
        Some(p) => Err(p.clone()),
        None => Ok(()),
    }
}

/// [`check_package`] with the `sheets` that may have changed.
fn check_parts(
    orig: &[u8],
    out: &[u8],
    sheets: &[&str],
    r: &mut GateReport,
    ctx: &mut Ctx,
) -> Result<(), String> {
    let mut a = ZipArchive::new(Cursor::new(orig))
        .map_err(|e| format!("original is not a zip package: {e}"))?;
    let mut b = ZipArchive::new(Cursor::new(out))
        .map_err(|e| format!("output is not a zip package: {e}"))?;
    r.parts_total = a.len();
    let names_a: Vec<String> = (0..a.len())
        .map(|i| {
            a.name_for_index(i)
                .and_then(Result::ok)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    let names_b: Vec<String> = (0..b.len())
        .map(|i| {
            b.name_for_index(i)
                .and_then(Result::ok)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    let removed: Vec<&String> = names_a.iter().filter(|n| !names_b.contains(n)).collect();
    if let Some(n) = names_b.iter().find(|n| !names_a.contains(n)) {
        return Err(format!("{n} was added"));
    }
    for n in &removed {
        if !n.ends_with("calcChain.xml") {
            return Err(format!("{n} was removed"));
        }
        r.parts_removed.push((*n).clone());
    }
    let kept: Vec<&String> = names_a.iter().filter(|n| names_b.contains(n)).collect();
    if kept.iter().zip(&names_b).any(|(x, y)| *x != y) {
        return Err("the entries are not in their original order".into());
    }
    let chain = !removed.is_empty();
    for (j, name) in names_b.iter().enumerate() {
        let i = names_a.iter().position(|n| n == name).unwrap_or(0);
        let (_, xa, ca) = raw_entry(&mut a, i)?;
        let (_, xb, cb) = raw_entry(&mut b, j)?;
        let same = ca == cb && xa == xb;
        if sheets.contains(&name.as_str()) {
            // Its content is checked by `holds_sheet`, on another thread.
            r.parts_changed.push(name.clone());
            continue;
        }
        let is_sst = name.ends_with("sharedStrings.xml");
        if is_sst {
            ctx.sst_old = Some(read_entry(&mut a, i)?);
            ctx.sst_new = Some(if same {
                ctx.sst_old.clone().unwrap_or_default()
            } else {
                read_entry(&mut b, j)?
            });
        }
        if name == "xl/styles.xml" {
            ctx.styles_new = Some(read_entry(&mut b, j)?);
        }
        if same {
            r.parts_identical += 1;
            continue;
        }
        r.parts_changed.push(name.clone());
        if is_sst {
            if let (Some(o), Some(n)) = (&ctx.sst_old, &ctx.sst_new) {
                no_new_characters(n, Some(o)).map_err(|e| format!("{name}: {e}"))?;
                if sst_appended_bytes(o, n) {
                    continue;
                }
            }
        }
        let (old, new) = (read_entry(&mut a, i)?, read_entry(&mut b, j)?);
        no_new_characters(&new, Some(&old)).map_err(|e| format!("{name}: {e}"))?;
        let (old, new) = (parse(&old, name)?, parse(&new, name)?);
        let ok = match name.as_str() {
            _ if is_sst => appended(&old, &new),
            "xl/styles.xml" => styles_added(&old, &new),
            "xl/workbook.xml" => {
                let calc = new.child("calcPr");
                calc.is_some_and(|c| c.get("fullCalcOnLoad") == Some("1"))
                    && ser(&without(&old, |e| e.local() == "calcPr"))
                        == ser(&without(&new, |e| e.local() == "calcPr"))
                    && match (old.child("calcPr"), calc) {
                        (Some(o), Some(n)) => {
                            let rest = |e: &El| {
                                let mut e = e.clone();
                                e.attrs.retain(|(k, _)| k != "fullCalcOnLoad");
                                ser(&e)
                            };
                            rest(o) == rest(n)
                        }
                        _ => true,
                    }
            }
            "xl/_rels/workbook.xml.rels" if chain => {
                ser(&without(&old, |e| {
                    e.get("Type").is_some_and(|t| t.ends_with("/calcChain"))
                })) == ser(&new)
            }
            "[Content_Types].xml" if chain => {
                ser(&without(&old, |e| {
                    e.get("PartName")
                        .is_some_and(|p| p.ends_with("calcChain.xml"))
                })) == ser(&new)
            }
            _ => false,
        };
        if !ok {
            return Err(format!("{name} changed"));
        }
    }
    Ok(())
}

/// Where the `<sheetData>` body of a sheet part starts and ends (`<sheetData/>`: empty).
fn body(xml: &[u8]) -> Option<(usize, usize)> {
    let s = find_tag(xml, b"sheetData", 0)?;
    let oe = tag_end(xml, s)?;
    if xml[oe - 2] == b'/' {
        return Some((oe, oe));
    }
    let close = rfind(&xml[oe..], b"</sheetData>")? + oe;
    Some((oe, close))
}

/// Offset of the last `needle` in `hay` (searched from the end).
fn rfind(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).rposition(|w| w == needle)
}

/// Offset of the last `<row` start tag in `hay`.
fn rfind_row(hay: &[u8]) -> Option<usize> {
    let mut end = hay.len();
    while let Some(i) = rfind(&hay[..end], b"<row") {
        if matches!(
            hay.get(i + 4),
            Some(b' ' | b'>' | b'/' | b'\t' | b'\n' | b'\r')
        ) {
            return Some(i);
        }
        end = i;
    }
    None
}

/// Length of the common prefix of `a` and `b`.
fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    const STEP: usize = 4096;
    let n = a.len().min(b.len());
    let mut i = 0;
    while i + STEP <= n && a[i..i + STEP] == b[i..i + STEP] {
        i += STEP;
    }
    while i < n && a[i] == b[i] {
        i += 1;
    }
    i
}

/// Length of the common suffix of `a` and `b`, at most `max`.
fn common_suffix(a: &[u8], b: &[u8], max: usize) -> usize {
    const STEP: usize = 4096;
    let n = a.len().min(b.len()).min(max);
    let (la, lb) = (a.len(), b.len());
    let mut i = 0;
    while i + STEP <= n && a[la - i - STEP..la - i] == b[lb - i - STEP..lb - i] {
        i += STEP;
    }
    while i < n && a[la - i - 1] == b[lb - i - 1] {
        i += 1;
    }
    i
}

/// The ranges of the two `<sheetData>` bodies that hold every byte that differs, widened
/// to whole rows: the bytes before and after are the same in both.
fn window(a: &[u8], b: &[u8]) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
    let p = common_prefix(a, b);
    if p == a.len() && p == b.len() {
        return (p..p, p..p);
    }
    let q = common_suffix(a, b, a.len().min(b.len()) - p);
    let start = rfind_row(&a[..p]).unwrap_or(0);
    let tail = a.len() - q;
    let end_a = find(a, b"<row", tail).unwrap_or(a.len());
    let end_b = end_a + b.len() - a.len();
    (start..end_a, start..end_b)
}

/// The `<dimension>` tag of a head and its range: (tag span, (r0, c0, r1, c1)).
type Dim = Option<(std::ops::Range<usize>, Option<(u32, u32, u32, u32)>)>;

fn dimension(head: &[u8]) -> Dim {
    let s = find_tag(head, b"dimension", 0)?;
    let e = tag_end(head, s)?;
    let range = cell_scan::attr(&head[s..e], b"ref")
        .and_then(|v| std::str::from_utf8(v).ok())
        .and_then(|v| crate::xlsx::parse_range(v).ok())
        .map(|(a, b)| (a.row, a.col, b.row, b.col));
    Some((s..e, range))
}

struct SheetCheck<'a> {
    sheet: String,
    want: &'a Wanted,
    recalc: &'a HashSet<(u32, u32)>,
    ctx: &'a mut Ctx,
    problems: Vec<String>,
    changed: Vec<ChangedCell>,
    seen: HashSet<(u32, u32)>,
}

/// A cell's value and formula as the verifier model has them (for the revision diff).
struct Seen {
    value: Option<String>,
    formula: Option<String>,
}

impl SheetCheck<'_> {
    /// Checks the sheet: the head, the tail and the rows. Only the rows around the bytes
    /// that differ are read (the rest is byte-identical to the original); with `whole`, or
    /// when a written cell lies outside that window, every row.
    fn check(&mut self, orig: &[u8], out: &[u8], whole: bool) -> Result<(), String> {
        let (ba, ca) = body(orig).ok_or("original sheet: no <sheetData>")?;
        let (bb, cb) = body(out).ok_or("patched sheet: no <sheetData>")?;
        if orig[ca..] != out[cb..] {
            return Err("the sheet changed after <sheetData>".into());
        }
        self.check_head(&orig[..ba], &out[..bb])?;
        let (a, b) = (&orig[ba..ca], &out[bb..cb]);
        let (wa, wb) = if whole {
            (0..a.len(), 0..b.len())
        } else {
            window(a, b)
        };
        let (wa, wb) = (wa.start + ba..wa.end + ba, wb.start + bb..wb.end + bb);
        let ra = cell_scan::rows_in(orig, wa.clone()).ok_or("original rows not readable")?;
        let rb = cell_scan::rows_in(out, wb.clone()).ok_or("patched rows not readable")?;
        // The window's rows stay between the rows around it.
        let prev =
            rfind_row(&orig[ba..wa.start]).and_then(|i| cell_scan::row_number_at(orig, ba + i));
        let next = (wa.end < ca)
            .then(|| cell_scan::row_number_at(orig, wa.end))
            .flatten();
        if let (Some(p), Some(first)) = (prev, rb.first()) {
            if first.r <= p {
                return Err(format!("row {} is out of order", first.r));
            }
        }
        if let (Some(n), Some(last)) = (next, rb.last()) {
            if last.r >= n {
                return Err(format!("row {} is out of order", last.r));
            }
        }
        let written_rows: HashSet<u32> = self.want.keys().map(|p| p.0 + 1).collect();
        let mut masters: Option<Masters> = None;
        let mut i = 0;
        for (j, row) in rb.iter().enumerate() {
            let gap_start = if j == 0 { wb.start } else { rb[j - 1].end };
            if !out[gap_start..row.start]
                .iter()
                .all(u8::is_ascii_whitespace)
            {
                return Err(format!("text between rows before row {}", row.r));
            }
            if i < ra.len() && ra[i].r < row.r {
                return Err(format!("row {} was removed", ra[i].r));
            }
            match ra.get(i) {
                Some(old) if old.r == row.r => {
                    i += 1;
                    if orig[old.start..old.end] != out[row.start..row.end]
                        || written_rows.contains(&row.r)
                    {
                        self.check_row(orig, old, out, row, &mut masters)?;
                    }
                }
                _ => self.check_new_row(out, row)?,
            }
        }
        if let Some(old) = ra.get(i) {
            return Err(format!("row {} was removed", old.r));
        }
        let end = rb.last().map_or(wb.start, |r| r.end);
        if !out[end..wb.end].iter().all(u8::is_ascii_whitespace) {
            return Err("text after the last changed row".into());
        }
        Ok(())
    }

    fn check_head(&mut self, a: &[u8], b: &[u8]) -> Result<(), String> {
        if a == b {
            return Ok(());
        }
        let (Some((sa, da)), Some((sb, db))) = (dimension(a), dimension(b)) else {
            return Err("the sheet head changed".into());
        };
        if a[..sa.start] != b[..sb.start] || a[sa.end..] != b[sb.end..] {
            return Err("the sheet head changed outside <dimension>".into());
        }
        let (Some(old), Some(new)) = (da, db) else {
            return Err("<dimension> is not readable".into());
        };
        let mut want = old;
        for &(r, c) in self.want.keys() {
            want = (want.0.min(r), want.1.min(c), want.2.max(r), want.3.max(c));
        }
        if new != want {
            return Err(format!(
                "<dimension> is {new:?}, not the old range with the written cells {want:?}"
            ));
        }
        Ok(())
    }

    fn check_new_row(&mut self, out: &[u8], row: &RowLoc) -> Result<(), String> {
        let cells = cell_scan::row_cells(out, row).ok_or("a new row's cells are not readable")?;
        if cells.is_empty() {
            return Err(format!("empty row {} was added", row.r));
        }
        for c in &cells {
            if !self.want.contains_key(&(c.row, c.col)) {
                return Err(format!(
                    "{} was added",
                    crate::xlsx::cell_name(c.row, c.col)
                ));
            }
            self.written(None, out, c)?;
        }
        Ok(())
    }

    fn check_row(
        &mut self,
        orig: &[u8],
        a: &RowLoc,
        out: &[u8],
        b: &RowLoc,
        masters: &mut Option<Masters>,
    ) -> Result<(), String> {
        if orig[a.start..a.open_end] != out[b.start..b.open_end] {
            return Err(format!("the tag of row {} changed", a.r));
        }
        let ca = cell_scan::row_cells(orig, a).ok_or("original cells not readable")?;
        let cb = cell_scan::row_cells(out, b).ok_or("patched cells not readable")?;
        // Bytes between cells stay as they were.
        let gaps = |x: &[u8], row: &RowLoc, cells: &[CellLoc]| -> Vec<Vec<u8>> {
            let mut g = Vec::new();
            let mut at = row.body().start;
            for c in cells {
                g.push(x[at..c.start].to_vec());
                at = c.end;
            }
            g.push(x[at..row.body().end].to_vec());
            g.into_iter().filter(|v| !v.is_empty()).collect()
        };
        if gaps(orig, a, &ca) != gaps(out, b, &cb) {
            return Err(format!("row {} changed between its cells", a.r));
        }
        let mut k = 0;
        for c in &cb {
            let p = (c.row, c.col);
            if k < ca.len() && ca[k].col < c.col {
                return Err(format!(
                    "{} was removed",
                    crate::xlsx::cell_name(ca[k].row, ca[k].col)
                ));
            }
            let old = ca.get(k).filter(|o| o.col == c.col);
            if old.is_some() {
                k += 1;
            }
            let same = old.is_some_and(|o| orig[o.start..o.end] == out[c.start..c.end]);
            if self.want.contains_key(&p) {
                let before = match old {
                    Some(o) => Some(self.seen_of(orig, o, false, masters, orig)?),
                    None => None,
                };
                self.written(before, out, c)?;
            } else if same {
                continue;
            } else if self.recalc.contains(&p) {
                let o = old.ok_or_else(|| {
                    format!("recalculated {} is new", crate::xlsx::cell_name(p.0, p.1))
                })?;
                Self::recalculated(&orig[o.start..o.end], &out[c.start..c.end])
                    .map_err(|e| format!("{}: {e}", crate::xlsx::cell_name(p.0, p.1)))?;
            } else {
                return Err(format!("{} changed", crate::xlsx::cell_name(p.0, p.1)));
            }
        }
        if k < ca.len() {
            return Err(format!(
                "{} was removed",
                crate::xlsx::cell_name(ca[k].row, ca[k].col)
            ));
        }
        Ok(())
    }

    /// A recalculated formula: only `t` and `<v>` differ, and `ca="1"` of the formula, the mark of a
    /// value that is kept.
    fn recalculated(a: &[u8], b: &[u8]) -> Result<(), String> {
        let a = parse(a, "the original cell")?;
        let b = parse(b, "the recalculated cell")?;
        let strip = |e: &El| {
            let mut e = e.clone();
            e.attrs.retain(|(k, _)| k != "t");
            e.children
                .retain(|n| !matches!(n, Node::El(x) if x.local() == "v"));
            if let Some(f) = e.child_mut("f") {
                f.attrs
                    .retain(|(k, v)| k != "ca" || (v != "1" && v != "true"));
            }
            ser(&e)
        };
        if a.child("f").is_none() || strip(&a) != strip(&b) {
            return Err("changed more than its cached value".into());
        }
        if !matches!(b.get("t"), None | Some("n" | "b" | "str" | "e")) {
            return Err("cached value of an unknown type".into());
        }
        Ok(())
    }

    /// Value and formula of a cell as the verifier model reads them.
    fn seen_of(
        &mut self,
        x: &[u8],
        c: &CellLoc,
        new: bool,
        masters: &mut Option<Masters>,
        whole: &[u8],
    ) -> Result<Seen, String> {
        let raw = cell_scan::read_cell(x, c);
        let mut formula = None;
        if let Some((tag, text)) = raw.f {
            if !text.is_empty() {
                formula = Some(norm_formula(&cell_scan::unescape(text).unwrap_or_default()));
            } else if cell_scan::attr(tag, b"t") == Some(b"shared") {
                let m = masters.get_or_insert_with(|| shared_masters(whole));
                if let Some(((mr, mc), t)) = cell_scan::attr(tag, b"si").and_then(|si| m.get(si)) {
                    let tr = refs::edit_formula(
                        t,
                        &RefEdit::Translate {
                            drow: c.row as i64 - *mr as i64,
                            dcol: c.col as i64 - *mc as i64,
                        },
                        None,
                    );
                    formula = Some(norm_formula(&tr));
                }
            }
        }
        let v = raw.v.and_then(cell_scan::unescape).unwrap_or_default();
        let value = match raw.t {
            Some(b"s") => v
                .parse::<usize>()
                .ok()
                .and_then(|i| self.ctx.text(new, i))
                .unwrap_or_default(),
            Some(b"inlineStr") => raw.inline.unwrap_or_default(),
            _ if formula.is_some() => String::new(),
            _ => v.parse::<f64>().map(|n| format!("{n}")).unwrap_or(v),
        };
        Ok(Seen {
            value: (!value.is_empty()).then_some(value),
            formula,
        })
    }

    /// A written cell holds what the ops ask.
    fn written(&mut self, before: Option<Seen>, out: &[u8], c: &CellLoc) -> Result<(), String> {
        let p = (c.row, c.col);
        let at = crate::xlsx::cell_name(p.0, p.1);
        self.seen.insert(p);
        let el = parse(&out[c.start..c.end], &at)?;
        if let Some(s) = el.get("s") {
            let s: usize = s.parse().map_err(|_| format!("{at}: bad format index"))?;
            if s >= self.ctx.xf_count() {
                return Err(format!("{at}: format {s} is not in the styles"));
            }
        }
        let raw = cell_scan::read_cell(out, c);
        let v = raw.v.and_then(cell_scan::unescape);
        let ok = match &self.want[&p] {
            Expect::Blank => raw.f.is_none() && raw.v.is_none() && raw.inline.is_none(),
            Expect::Number(n) => {
                raw.f.is_none()
                    && matches!(raw.t, None | Some(b"n"))
                    && v.and_then(|v| v.parse::<f64>().ok()) == Some(*n)
            }
            Expect::Bool(b) => {
                raw.f.is_none()
                    && raw.t == Some(b"b")
                    && v.as_deref() == Some(if *b { "1" } else { "0" })
            }
            Expect::Error(e) => {
                raw.f.is_none() && raw.t == Some(b"e") && v.as_deref() == Some(e.as_str())
            }
            Expect::Text(t) => {
                raw.f.is_none()
                    && match raw.t {
                        Some(b"s") => {
                            v.and_then(|v| v.parse::<usize>().ok())
                                .and_then(|i| self.ctx.text(true, i))
                                .as_deref()
                                == Some(t.as_str())
                        }
                        Some(b"inlineStr") => raw.inline.as_deref() == Some(t.as_str()),
                        _ => false,
                    }
            }
            Expect::Formula(f) => {
                let norm = |s: &str| {
                    norm_formula(s)
                        .to_ascii_lowercase()
                        .replace("_xlfn.", "")
                        .replace("_xlws.", "")
                        .replace('\'', "")
                };
                raw.f.is_some_and(|(_, text)| {
                    cell_scan::unescape(text).is_some_and(|t| norm(&t) == norm(f))
                })
            }
        };
        if !ok {
            return Err(format!("{at} does not hold the written value"));
        }
        let mut none = None;
        let after = self.seen_of(out, c, true, &mut none, out)?;
        let (ov, of) = before.map_or((None, None), |b| (b.value, b.formula));
        if (ov.as_ref(), of.as_ref()) != (after.value.as_ref(), after.formula.as_ref())
            && self.changed.len() < MAX_CHANGED_CELLS
        {
            self.changed.push(ChangedCell {
                sheet: self.sheet.clone(),
                row: p.0,
                col: p.1,
                old_value: ov,
                old_formula: of,
                new_value: after.value,
                new_formula: after.formula,
            });
        }
        Ok(())
    }
}

/// Shared formula masters of a sheet by `si`.
fn shared_masters(xml: &[u8]) -> Masters {
    let mut out = HashMap::new();
    let Some(rows) = cell_scan::scan_rows(xml) else {
        return out;
    };
    for c in cell_scan::formula_cells(xml, rows.body).unwrap_or_default() {
        let raw = cell_scan::read_cell(xml, &c);
        if let Some((tag, text)) = raw.f {
            if !text.is_empty() && cell_scan::attr(tag, b"t") == Some(b"shared") {
                if let (Some(si), Some(t)) =
                    (cell_scan::attr(tag, b"si"), cell_scan::unescape(text))
                {
                    out.insert(si.to_vec(), ((c.row, c.col), t));
                }
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "gate_cells_tests.rs"]
mod tests;
