//! Scoped verification gate of a filter change spliced into a worksheet
//! ([`crate::xlsx::filter_patch`]), like [`crate::gate_cells`] for cells.
//!
//! The full gate loads both workbooks into the verifier model, which a sheet part past the
//! per-part cap cannot be. A change of the sheet's own AutoFilter may change only the
//! sheet's `<autoFilter>`, the `hidden` flag of the rows the op hides or shows, the sheet's
//! hidden name `_xlnm._FilterDatabase` and what every worksheet edit changes, so this gate
//! checks exactly that, from the op and the two packages:
//! - **package**: the same entries in the same order; every entry but the sheet and the
//!   workbook part is byte-identical (compressed bytes and CRC);
//! - **workbook part**: equal but for `calcPr` (`fullCalcOnLoad="1"` is set) and the sheet's
//!   `_xlnm._FilterDatabase`, which is there, hidden and over the filter range exactly when
//!   the op writes a filter;
//! - **sheet**: both parts are read as streams, side by side, never whole: every byte is the
//!   same but for the `<autoFilter>` element and the `hidden` attribute of `<row>` start
//!   tags; a row the op hides is hidden (an empty `<row r hidden="1"/>` may be added for a
//!   row the sheet did not have), a row it shows is not, every other row keeps its tag;
//! - **characters**: what was written (the row tags, the part after the rows, the workbook part)
//!   has no character XML cannot hold that was not there;
//! - **filter**: the written `<autoFilter>` reads back as asked: the op's range, its columns
//!   as given, the old filter's other columns inside the range kept, the cleared ones gone;
//!   none when the op removes the filter;
//! - **patch**: the descriptor names the rows the gate saw change and the filter it read;
//! - **view**: the package opens in the viewer.

use std::collections::BTreeSet;
use std::io::{Cursor, Read};
use std::sync::mpsc::{sync_channel, Receiver};

use zip::ZipArchive;

use crate::gate::GateReport;
use crate::verifier::wellformed::no_new_characters;
use crate::verifier::xml::{self, El, Node};
use crate::xlsx::auto_filter::{filter_of, AutoFilter, FilterColumn, FILTER_DATABASE};
use crate::xlsx::filter_patch::{
    filter_span, row_hidden, tag_attrs, walk_sheet, FilterPatch, Piece,
};
use crate::xlsx::ops::Op;
use crate::xlsx::sort::Rect;
use crate::xlsx::Workbook;

const WORKBOOK: &str = "xl/workbook.xml";
const MAX_PROBLEMS: usize = 20;

/// What the op asks.
struct Want {
    sheet: String,
    range: Option<Rect>,
    set: Vec<FilterColumn>,
    clear: Vec<u32>,
    hide: BTreeSet<u32>,
    show: BTreeSet<u32>,
}

fn want_of(ops: &[Op]) -> Result<Want, String> {
    let [Op::SetAutoFilter {
        sheet,
        table: None,
        range,
        set,
        clear,
        hide,
        show,
    }] = ops
    else {
        return Err(
            "only one set_auto_filter op on the sheet's own filter is verified here".into(),
        );
    };
    let rows = |v: &[u32]| -> Result<BTreeSet<u32>, String> {
        v.iter()
            .map(|r| match r {
                1..=1_048_576 => Ok(r - 1),
                _ => Err(format!("row {r} out of range")),
            })
            .collect()
    };
    Ok(Want {
        sheet: sheet.clone(),
        range: match range {
            Some(a) => Some(Rect::parse(a).ok_or_else(|| format!("bad range '{a}'"))?),
            None => None,
        },
        set: set.clone(),
        clear: clear.clone(),
        hide: rows(hide)?,
        show: rows(show)?,
    })
}

/// Checks a filter splice: `orig_zip`/`out_zip` the packages, `ops` the op, `patch` what the
/// splice reports it did.
pub fn verify_filter_patch(
    orig_zip: &[u8],
    out_zip: &[u8],
    ops: &[Op],
    patch: &FilterPatch,
) -> GateReport {
    let mut r = GateReport::default();
    let want = match want_of(ops) {
        Ok(w) => w,
        Err(e) => {
            r.problems.push(e);
            return r;
        }
    };
    let mut run = || -> Result<(), String> {
        let (name, index, part) = sheet_of(orig_zip, &want.sheet)?;
        if (name.as_str(), index, part.as_str())
            != (patch.sheet.as_str(), patch.index, patch.part.as_str())
        {
            return Err(format!(
                "the patch names sheet '{}' #{} ({}), the op's is '{name}' #{index} ({part})",
                patch.sheet, patch.index, patch.part
            ));
        }
        check_package(orig_zip, out_zip, &part, &mut r)?;
        check_workbook(orig_zip, out_zip, &name, index, want.range, &mut r.problems)?;
        let seen = check_sheet(orig_zip, out_zip, &part, &want, &mut r.problems)?;
        if r.problems.is_empty() {
            if seen.filter != patch.filter {
                r.problems.push(format!(
                    "the patch reports filter {:?}, the sheet has {:?}",
                    patch.filter, seen.filter
                ));
            }
            for (what, got, says) in [
                ("hidden", &seen.hidden, &patch.hidden),
                ("shown", &seen.shown, &patch.shown),
                ("inserted", &seen.inserted, &patch.inserted),
            ] {
                if got != says {
                    r.problems.push(format!(
                        "the patch reports rows {says:?} {what}, the sheet has {got:?}"
                    ));
                }
            }
        }
        let view = crate::xlsx::view::ViewWorkbook::from_bytes(out_zip.to_vec())
            .map_err(|e| format!("view: {e}"))?;
        if !view.sheet_names().iter().any(|n| n == &name) {
            r.problems.push(format!("view: no sheet '{name}'"));
        }
        Ok(())
    };
    if let Err(e) = run() {
        r.problems.push(e);
    }
    if r.problems.len() > MAX_PROBLEMS {
        let more = r.problems.len() - MAX_PROBLEMS;
        r.problems.truncate(MAX_PROBLEMS);
        r.problems.push(format!("… {more} more"));
    }
    r.ok = r.problems.is_empty();
    r
}

/// The sheet's exact name, index and part in `zip`.
fn sheet_of(zip: &[u8], sheet: &str) -> Result<(String, usize, String), String> {
    let mut wb = Workbook::open(zip.to_vec())?;
    let sheets = wb.sheets()?;
    let info = crate::xlsx::resolve_sheet(&sheets, sheet)?;
    let index = sheets.iter().position(|s| s.name == info.name).unwrap_or(0);
    Ok((info.name.clone(), index, info.part.clone()))
}

/// A raw (compressed) entry of a zip: name, CRC, size and compressed bytes.
type RawEntry = (String, u32, u64, Option<Vec<u8>>);

/// The raw entries of a zip, in order.
fn raw_entries(zip: &[u8]) -> Result<Vec<RawEntry>, String> {
    let mut a = ZipArchive::new(Cursor::new(zip)).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(a.len());
    for i in 0..a.len() {
        let mut f = a.by_index_raw(i).map_err(|e| e.to_string())?;
        let name = f.name().map_err(|e| e.to_string())?.to_string();
        out.push((name, f.crc32(), f.size(), None));
        let mut raw = Vec::with_capacity(f.compressed_size() as usize);
        f.read_to_end(&mut raw).map_err(|e| e.to_string())?;
        out.last_mut().expect("pushed").3 = Some(raw);
    }
    Ok(out)
}

fn check_package(orig: &[u8], out: &[u8], part: &str, r: &mut GateReport) -> Result<(), String> {
    let a = raw_entries(orig)?;
    let b = raw_entries(out)?;
    r.parts_total = a.len();
    let names = |v: &[RawEntry]| -> Vec<String> { v.iter().map(|e| e.0.clone()).collect() };
    if names(&a) != names(&b) {
        let (na, nb) = (names(&a), names(&b));
        r.parts_added = nb.iter().filter(|n| !na.contains(n)).cloned().collect();
        r.parts_removed = na.iter().filter(|n| !nb.contains(n)).cloned().collect();
        return Err("package: the entries differ".into());
    }
    for (x, y) in a.iter().zip(&b) {
        if x == y {
            r.parts_identical += 1;
            continue;
        }
        r.parts_changed.push(x.0.clone());
        if x.0 != part && x.0 != WORKBOOK {
            r.problems.push(format!(
                "package: {} changed, only the sheet and the workbook may",
                x.0
            ));
        }
    }
    Ok(())
}

fn read_part(zip: &[u8], part: &str) -> Result<Vec<u8>, String> {
    let mut a = ZipArchive::new(Cursor::new(zip)).map_err(|e| e.to_string())?;
    let mut f = a.by_name(part).map_err(|e| format!("{part}: {e}"))?;
    let mut v = Vec::new();
    f.read_to_end(&mut v).map_err(|e| format!("{part}: {e}"))?;
    Ok(v)
}

/// The workbook root without the sheet's filter name and `calcPr`'s `fullCalcOnLoad`, and
/// the filter names of the sheet it took out.
fn workbook_rest(root: &El, index: usize) -> (El, Vec<El>) {
    let mut root = root.clone();
    let local = index.to_string();
    let mut names = vec![];
    for n in root.children.iter_mut() {
        let Node::El(e) = n else { continue };
        match e.local() {
            "calcPr" => {
                e.remove("fullCalcOnLoad");
                if e.get("calcCompleted") == Some("1") {
                    e.remove("calcCompleted");
                }
            }
            "definedNames" => {
                e.children.retain(|n| match n {
                    Node::El(d)
                        if d.get("name")
                            .is_some_and(|x| x.eq_ignore_ascii_case(FILTER_DATABASE))
                            && d.get("localSheetId") == Some(local.as_str()) =>
                    {
                        names.push(d.clone());
                        false
                    }
                    _ => true,
                });
            }
            _ => {}
        }
    }
    root.children.retain(|n| {
        !matches!(n, Node::El(e) if matches!(e.local(), "calcPr" | "definedNames")
            && e.attrs.is_empty() && e.els().next().is_none())
    });
    (root, names)
}

fn serialize(e: &El) -> String {
    let mut s = String::new();
    xml::write_el(e, &mut s);
    s
}

/// The area of a `_xlnm._FilterDatabase` text (`'Sheet'!$A$1:$D$9`): the sheet and range.
fn name_area(text: &str) -> Option<(String, Rect)> {
    let (sheet, area) = text.trim().rsplit_once('!')?;
    let sheet = sheet
        .strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .map_or_else(|| sheet.to_string(), |s| s.replace("''", "'"));
    Some((sheet, Rect::parse(&area.replace('$', ""))?))
}

fn check_workbook(
    orig: &[u8],
    out: &[u8],
    sheet: &str,
    index: usize,
    range: Option<Rect>,
    problems: &mut Vec<String>,
) -> Result<(), String> {
    let (a, b) = (read_part(orig, WORKBOOK)?, read_part(out, WORKBOOK)?);
    no_new_characters(&b, Some(&a)).map_err(|e| format!("{WORKBOOK}: {e}"))?;
    let a = xml::parse(&a).map_err(|e| format!("{WORKBOOK}: {e}"))?;
    let b = xml::parse(&b).map_err(|e| format!("{WORKBOOK}: {e}"))?;
    if b.root.child("calcPr").and_then(|c| c.get("fullCalcOnLoad")) != Some("1") {
        problems.push("workbook: calcPr fullCalcOnLoad is not set".into());
    }
    let (ra, _) = workbook_rest(&a.root, index);
    let (rb, names) = workbook_rest(&b.root, index);
    if serialize(&ra) != serialize(&rb) {
        problems.push("workbook: changed beyond calcPr and the filter name".into());
    }
    match (range, names.as_slice()) {
        (None, []) => {}
        (None, _) => problems.push(format!("workbook: {FILTER_DATABASE} kept without a filter")),
        (Some(_), []) => problems.push(format!("workbook: no {FILTER_DATABASE}")),
        (Some(want), [n]) => {
            if !matches!(n.get("hidden"), Some("1" | "true")) {
                problems.push(format!("workbook: {FILTER_DATABASE} is not hidden"));
            }
            match name_area(&n.text()) {
                Some((s, r)) if s == sheet && r == want => {}
                _ => problems.push(format!(
                    "workbook: {FILTER_DATABASE} is '{}', want {} on '{sheet}'",
                    n.text(),
                    want.to_a1()
                )),
            }
        }
        (Some(_), _) => problems.push(format!("workbook: {FILTER_DATABASE} written twice")),
    }
    Ok(())
}

/// What one side's stream sends.
enum Msg {
    Bytes(Vec<u8>),
    Row(u32, Vec<u8>),
    Tail(Vec<u8>),
    /// The stream ended: the part's size, or `None` when it did not read.
    End(Option<u64>),
    Failed(String),
}

/// One side of the comparison: its stream and the bytes not compared yet.
struct Side {
    rx: Receiver<Msg>,
    buf: Vec<u8>,
    off: usize,
    front: Option<Msg>,
}

impl Side {
    /// Pulls until there are bytes to compare or a message other than bytes.
    fn pull(&mut self) {
        while self.front.is_none() && self.off >= self.buf.len() {
            match self.rx.recv() {
                Ok(Msg::Bytes(v)) => {
                    self.buf = v;
                    self.off = 0;
                }
                Ok(m) => self.front = Some(m),
                Err(_) => self.front = Some(Msg::Failed("the stream stopped".into())),
            }
        }
    }
}

/// What the gate read in the output sheet.
#[derive(Default)]
struct Seen {
    filter: Option<AutoFilter>,
    hidden: Vec<u32>,
    shown: Vec<u32>,
    inserted: Vec<u32>,
}

fn stream(zip: &[u8], part: &str, tx: std::sync::mpsc::SyncSender<Msg>) {
    let go = || -> Result<Option<u64>, String> {
        let mut a = ZipArchive::new(Cursor::new(zip)).map_err(|e| e.to_string())?;
        let f = a.by_name(part).map_err(|e| format!("{part}: {e}"))?;
        walk_sheet(f, u64::MAX, |p| {
            let m = match p {
                Piece::Bytes(b) => Msg::Bytes(b.to_vec()),
                Piece::Row { r, tag } => Msg::Row(r, tag.to_vec()),
                Piece::Tail(t) => Msg::Tail(t.to_vec()),
            };
            tx.send(m).map_err(|_| "stopped".to_string())
        })
    };
    let end = match go() {
        Ok(n) => Msg::End(n),
        Err(e) => Msg::Failed(e),
    };
    let _ = tx.send(end);
}

/// The attributes of a row tag but `hidden`, as (name, value) pairs in order.
fn other_attrs(tag: &[u8]) -> Option<Vec<(&[u8], &[u8])>> {
    Some(
        tag_attrs(tag)?
            .into_iter()
            .map(|a| (&tag[a.name.0..a.name.1], &tag[a.val.0..a.val.1]))
            .filter(|(k, _)| *k != b"hidden")
            .collect(),
    )
}

/// The filter the op asks for, from the sheet's filter before it.
fn wanted_filter(old: Option<&AutoFilter>, w: &Want) -> Option<AutoFilter> {
    let range = w.range?;
    let mut columns: Vec<FilterColumn> = old
        .map(|f| f.columns.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|c| {
            (range.first_col..=range.last_col).contains(&c.col)
                && !w.clear.contains(&c.col)
                && !w.set.iter().any(|s| s.col == c.col)
        })
        .collect();
    columns.extend(w.set.iter().cloned());
    columns.sort_by_key(|c| c.col);
    Some(AutoFilter { range, columns })
}

/// The `<autoFilter>` of a tail and the tail without it; `None` when the tail does not
/// read.
fn split_tail(tail: &[u8]) -> Option<(Option<AutoFilter>, Vec<u8>)> {
    let (own, _) = filter_span(tail)?;
    Some(match own {
        Some((a, b)) => {
            let f = xml::parse(&tail[a..b])
                .ok()
                .and_then(|d| filter_of(&d.root));
            (f, [&tail[..a], &tail[b..]].concat())
        }
        None => (None, tail.to_vec()),
    })
}

fn check_sheet(
    orig: &[u8],
    out: &[u8],
    part: &str,
    w: &Want,
    problems: &mut Vec<String>,
) -> Result<Seen, String> {
    std::thread::scope(|s| {
        let (ta, ra) = sync_channel(8);
        let (tb, rb) = sync_channel(8);
        s.spawn(move || stream(orig, part, ta));
        s.spawn(move || stream(out, part, tb));
        let mut o = Side {
            rx: ra,
            buf: vec![],
            off: 0,
            front: None,
        };
        let mut n = Side {
            rx: rb,
            buf: vec![],
            off: 0,
            front: None,
        };
        let res = compare(&mut o, &mut n, w, problems);
        // Stop both streams: their next send fails.
        drop(o);
        drop(n);
        res
    })
}

/// Everything between the row tags and the tail is compared byte for byte, so a character XML
/// cannot hold can be new only in those, and only they are looked at for one.
fn compare(
    o: &mut Side,
    n: &mut Side,
    w: &Want,
    problems: &mut Vec<String>,
) -> Result<Seen, String> {
    let mut seen = Seen::default();
    let mut at_row = 0u32;
    let mut met_hide: BTreeSet<u32> = BTreeSet::new();
    loop {
        o.pull();
        n.pull();
        let (ao, an) = (o.buf.len() - o.off, n.buf.len() - n.off);
        if ao > 0 && an > 0 {
            let k = ao.min(an);
            if o.buf[o.off..o.off + k] != n.buf[n.off..n.off + k] {
                return Err(format!("sheet: bytes differ after row {at_row}"));
            }
            o.off += k;
            n.off += k;
            continue;
        }
        if ao > 0 || an > 0 {
            return Err(format!("sheet: bytes differ after row {at_row}"));
        }
        let (fo, fn_) = (o.front.take(), n.front.take());
        match (fo, fn_) {
            (Some(Msg::Failed(e)), _) | (_, Some(Msg::Failed(e))) => {
                return Err(format!("sheet: {e}"));
            }
            (a, Some(Msg::Row(rn, tn)))
                if match &a {
                    Some(Msg::Row(ro, _)) => rn < *ro,
                    Some(Msg::Tail(_)) => true,
                    _ => false,
                } =>
            {
                // A row the output adds: only an empty hidden row the op hides.
                no_new_characters(&tn, None).map_err(|e| format!("sheet: row {rn}: {e}"))?;
                let r0 = rn - 1;
                let attrs = tag_attrs(&tn).unwrap_or_default();
                let only = attrs.len() == 2
                    && attrs.iter().any(|x| &tn[x.name.0..x.name.1] == b"r")
                    && row_hidden(&tn)
                    && tn.ends_with(b"/>");
                if !w.hide.contains(&r0) || !only {
                    problems.push(format!("sheet: row {rn} added"));
                }
                met_hide.insert(r0);
                seen.inserted.push(r0);
                seen.hidden.push(r0);
                at_row = rn;
                o.front = a;
            }
            (Some(Msg::Row(ro, to)), Some(Msg::Row(rn, tn))) => {
                if ro != rn {
                    return Err(format!("sheet: row {ro} became row {rn}"));
                }
                at_row = ro;
                no_new_characters(&tn, Some(&to)).map_err(|e| format!("sheet: row {ro}: {e}"))?;
                let r0 = ro - 1;
                let (was, is) = (row_hidden(&to), row_hidden(&tn));
                if w.hide.contains(&r0) {
                    met_hide.insert(r0);
                    if !is {
                        problems.push(format!("sheet: row {ro} is not hidden"));
                    }
                } else if w.show.contains(&r0) {
                    if is {
                        problems.push(format!("sheet: row {ro} is still hidden"));
                    }
                } else if to != tn {
                    problems.push(format!("sheet: the tag of row {ro} changed"));
                }
                if other_attrs(&to).is_none() || other_attrs(&to) != other_attrs(&tn) {
                    problems.push(format!("sheet: row {ro} changed beyond hidden"));
                }
                match (was, is) {
                    (false, true) => seen.hidden.push(r0),
                    (true, false) => seen.shown.push(r0),
                    _ => {}
                }
            }
            (Some(Msg::Tail(ta)), Some(Msg::Tail(tb))) => {
                no_new_characters(&tb, Some(&ta))
                    .map_err(|e| format!("sheet: after the rows: {e}"))?;
                let (Some((old, rest_a)), Some((new, rest_b))) = (split_tail(&ta), split_tail(&tb))
                else {
                    return Err("sheet: the part after the rows does not read".into());
                };
                if rest_a != rest_b {
                    problems.push("sheet: changed after the rows beyond autoFilter".into());
                }
                let want = wanted_filter(old.as_ref(), w);
                if new != want {
                    problems.push(format!("sheet: autoFilter is {new:?}, asked {want:?}"));
                }
                seen.filter = new;
                let missed: Vec<u32> = w
                    .hide
                    .iter()
                    .filter(|r| !met_hide.contains(r))
                    .map(|r| r + 1)
                    .collect();
                if !missed.is_empty() {
                    problems.push(format!("sheet: rows {missed:?} to hide are missing"));
                }
                o.pull();
                n.pull();
                return match (o.front.take(), n.front.take()) {
                    (Some(Msg::End(Some(_))), Some(Msg::End(Some(_)))) => Ok(seen),
                    _ => Err("sheet: the stream did not end after the tail".into()),
                };
            }
            (Some(Msg::End(None)), _) | (_, Some(Msg::End(None))) => {
                return Err("sheet: not a worksheet the filter splice reads".into());
            }
            _ => return Err(format!("sheet: the structure differs after row {at_row}")),
        }
    }
}

#[cfg(test)]
#[path = "gate_filter_tests.rs"]
mod tests;
