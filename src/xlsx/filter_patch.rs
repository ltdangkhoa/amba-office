//! The fast path of a change of a sheet's own AutoFilter ([`Op::SetAutoFilter`] without a
//! table), like [`super::cell_patch`] for typed cells.
//!
//! The engine's edit parses the whole worksheet into a tree, and refuses a worksheet part
//! past the per-part cap (a template of styled blanks out to the last column is hundreds of
//! megabytes of XML). A filter change touches only three things in the sheet: the
//! `<autoFilter>` element, and the `hidden` flag of the `<row>` start tags whose visibility
//! changes. Here the sheet part is inflated, spliced and deflated as a stream, in one pass
//! and without ever being whole in memory:
//! - every byte is copied as it is, but for the `<row>` start tags of the rows to hide or
//!   show (their `hidden` attribute is written or removed) and the `<autoFilter>` element,
//!   which is replaced, inserted at its schema position, or removed;
//! - a row to hide that has no `<row>` element gets an empty `<row r hidden="1"/>`, as the
//!   engine writes it;
//! - the sheet's hidden name `_xlnm._FilterDatabase` is written or removed in the workbook
//!   part, by the engine's own code (the workbook part is small);
//! - every other part is copied raw, and the workbook recalculates on load, as after any
//!   worksheet edit of the engine.
//!
//! The rows to hide and show come with the op: [`super::view::filter_plan`] works them out
//! on the parsed sheet with the crate's filter criteria, for both paths.
//!
//! [`edit_filter_fast`] takes the op when its sheet part is at least
//! [`FAST_FILTER_MIN_BYTES`] of XML or past the per-part cap, and hands smaller sheets to the
//! engine (`Ok(None)`). A filter op the splice does not take (a table's own filter, several
//! ops, a sheet whose XML it does not read: a namespace prefix, rows without numbers or out
//! of order, no `<sheetData>`) also goes to the engine, but is refused with
//! `filter refused [too_large]` when the sheet part is past the cap, since the engine would
//! refuse it with a less telling error. [`crate::gate_filter::verify_filter_patch`] checks
//! the result.

use std::collections::BTreeSet;
use std::io::{Cursor, Read};
use std::time::Instant;

use quick_xml::events::Event;
use zip::ZipArchive;

use super::auto_filter::{filter_of, filter_summary, write_filter, AutoFilter, AFTER_FILTER};
use super::auto_filter::{FilterColumn, FILTER_DATABASE};
use super::objects::AFTER_CF;
use super::ops::Op;
use super::scope::EditScope;
use super::sort::Rect;
use super::{EResult, Workbook};
use crate::verifier::xml::{self, El, Node};
use crate::zip_write::StreamDeflater;

/// Sheet parts with at least this much XML take the splice; smaller ones the engine.
pub const FAST_FILTER_MIN_BYTES: u64 = 32 << 20;
/// Most bytes before `<sheetData>`'s start tag ends.
const MAX_HEAD: usize = 64 << 20;
/// Most bytes from `</sheetData>` to the end of the part.
const MAX_TAIL: usize = 64 << 20;
/// Longest `<row>` start tag read.
const MAX_TAG: usize = 64 << 10;
/// Bytes inflated per read.
const READ: usize = 1 << 20;
/// Largest sheet part the splice writes (a zip entry without ZIP64 sizes).
const MAX_SHEET: u64 = u32::MAX as u64 - 1;

/// What the filter splice changed in its worksheet.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct FilterPatch {
    /// Sheet name.
    pub sheet: String,
    /// Index of the sheet in workbook order.
    pub index: usize,
    /// Worksheet part.
    pub part: String,
    /// The sheet's filter as written (`None`: removed), read back from the written element.
    pub filter: Option<AutoFilter>,
    /// 0-based rows the patch hid that were shown.
    pub hidden: Vec<u32>,
    /// 0-based rows the patch showed that were hidden.
    pub shown: Vec<u32>,
    /// 0-based rows that had no `<row>` element and got an empty hidden one.
    pub inserted: Vec<u32>,
    /// Bytes of the sheet XML before the patch.
    pub bytes_before: u64,
    /// Bytes of the sheet XML after the patch.
    pub bytes_after: u64,
}

/// A filter change done by the splice, ready for the scoped gate.
#[non_exhaustive]
pub struct FilterEdited {
    /// The saved package.
    pub bytes: Vec<u8>,
    /// What the op declared (as the engine's edit: the sheet's filter name).
    pub scope: EditScope,
    /// One summary line, as the engine writes it.
    pub applied: Vec<String>,
    /// What changed in the worksheet.
    pub patch: FilterPatch,
    /// Milliseconds per phase, in order.
    pub timings: Vec<(&'static str, f64)>,
}

/// The parts of a sheet filter op.
struct Spec<'a> {
    sheet: &'a str,
    range: Option<&'a str>,
    set: &'a [FilterColumn],
    clear: &'a [u32],
    hide: &'a [u32],
    show: &'a [u32],
}

fn spec(ops: &[Op]) -> Option<Spec<'_>> {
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
        return None;
    };
    // A new colour is written in the styles too.
    let new_color = |c: &FilterColumn| c.color.as_ref().is_some_and(|k| k.dxf.is_none());
    if set.iter().any(new_color) {
        return None;
    }
    Some(Spec {
        sheet,
        range: range.as_deref(),
        set,
        clear,
        hide,
        show,
    })
}

/// The declared inflated size of `part` in the zip `input`.
fn declared_size(input: &[u8], part: &str) -> EResult<u64> {
    let mut zip = ZipArchive::new(Cursor::new(input)).map_err(|e| e.to_string())?;
    let f = zip.by_name(part).map_err(|e| format!("{part}: {e}"))?;
    Ok(f.size())
}

fn too_large(part: &str) -> String {
    format!(
        "filter refused [too_large]: the sheet part {part} is past the size an edit reads whole, \
         and this filter change cannot be written without reading it"
    )
}

/// Applies a filter op by the splice when its sheet is large (see the module docs);
/// `Ok(None)`: use the engine.
pub fn edit_filter_fast(input: &[u8], ops: &[Op]) -> EResult<Option<FilterEdited>> {
    let Some(s) = spec(ops) else {
        return refuse_if_too_large(input, ops);
    };
    let mut wb = Workbook::open(input.to_vec())?;
    let name = wb.sheet(s.sheet)?.name;
    let part = wb.sheet_part(&name)?;
    let large = wb.over_part_cap(&part) || declared_size(input, &part)? >= FAST_FILTER_MIN_BYTES;
    if !large {
        return Ok(None);
    }
    match splice(input, wb, &s)? {
        Some(done) => Ok(Some(done)),
        None => refuse_if_too_large(input, ops),
    }
}

/// [`edit_filter_fast`] whatever the size of the sheet (a filter op it takes is always
/// spliced); `Ok(None)` for an op or a sheet it does not take.
pub fn edit_filter_spliced(input: &[u8], ops: &[Op]) -> EResult<Option<FilterEdited>> {
    let Some(s) = spec(ops) else {
        return Ok(None);
    };
    let wb = Workbook::open(input.to_vec())?;
    splice(input, wb, &s)
}

/// `Ok(None)`, or the typed refusal when one of the filter ops targets a sheet part past the
/// per-part cap.
fn refuse_if_too_large(input: &[u8], ops: &[Op]) -> EResult<Option<FilterEdited>> {
    if ops.is_empty() || !ops.iter().all(|o| matches!(o, Op::SetAutoFilter { .. })) {
        return Ok(None);
    }
    let mut wb = Workbook::open(input.to_vec())?;
    for op in ops {
        let Op::SetAutoFilter { sheet, .. } = op else {
            continue;
        };
        let Ok(info) = wb.sheet(sheet) else { continue };
        if !info.part.is_empty() && wb.has_part(&info.part) && wb.over_part_cap(&info.part) {
            return Err(too_large(&info.part));
        }
    }
    Ok(None)
}

fn rows0(v: &[u32]) -> EResult<BTreeSet<u32>> {
    v.iter().map(|r| super::apply::row_index(*r)).collect()
}

fn splice(input: &[u8], mut wb: Workbook, s: &Spec<'_>) -> EResult<Option<FilterEdited>> {
    let t0 = Instant::now();
    let mut timings: Vec<(&'static str, f64)> = Vec::new();
    let mut last = 0.0;
    let mut lap = |name: &'static str, timings: &mut Vec<(&'static str, f64)>| {
        let now = t0.elapsed().as_secs_f64() * 1000.0;
        timings.push((name, now - last));
        last = now;
    };
    let sheets = wb.sheets()?;
    let info = super::resolve_sheet(&sheets, s.sheet)?.clone();
    let index = sheets.iter().position(|x| x.name == info.name).unwrap_or(0);
    let name = info.name.clone();
    let part = wb.sheet_part(&name)?;
    let range = match s.range {
        Some(a) => Some(Rect::parse(a).ok_or_else(|| format!("bad range '{a}'"))?),
        None => None,
    };
    let hide = rows0(s.hide)?;
    let show = rows0(s.show)?;
    if let Some(r) = range {
        wb.check_sheet_filter(&part, r, s.set)?;
    }
    wb.set_filter_database(&name, range)?;
    lap("workbook", &mut timings);

    let mut zip = ZipArchive::new(Cursor::new(input)).map_err(|e| e.to_string())?;
    let entry = zip.by_name(&part).map_err(|e| format!("{part}: {e}"))?;
    if entry.size() > MAX_SHEET {
        return Ok(None);
    }
    let mut z = StreamDeflater::new();
    let mut rows = RowSplice::new(&hide, &show);
    let mut written_filter: Option<Option<AutoFilter>> = None;
    let mut written = 0u64;
    let mut failed: Option<String> = None;
    let read = walk_sheet(entry, MAX_SHEET, |piece| {
        match piece {
            Piece::Bytes(b) => {
                written += b.len() as u64;
                z.write(b);
            }
            Piece::Row { r, tag } => {
                for b in rows.row(r, tag) {
                    written += b.len() as u64;
                    z.write(&b);
                }
            }
            Piece::Tail(t) => {
                for b in rows.rest() {
                    written += b.len() as u64;
                    z.write(&b);
                }
                match rewrite_tail(t, range, s.set, s.clear) {
                    Ok(Some((bytes, f))) => {
                        written += bytes.len() as u64;
                        z.write(&bytes);
                        written_filter = Some(f);
                    }
                    Ok(None) => failed = Some(String::new()),
                    Err(e) => failed = Some(e),
                }
            }
        }
        Ok(())
    })?;
    match failed {
        Some(e) if !e.is_empty() => return Err(e),
        Some(_) => return Ok(None),
        None => {}
    }
    let (Some(bytes_before), Some(filter)) = (read, written_filter) else {
        return Ok(None);
    };
    let (raw, crc, size) = z.finish()?;
    debug_assert_eq!(size, written);
    lap("stream", &mut timings);
    let bytes = wb.save_deflated(&part, raw, crc, size)?;
    lap("save", &mut timings);
    let mut scope = EditScope::default();
    scope.names.insert(format!("{name}!{FILTER_DATABASE}"));
    let applied = vec![filter_summary(&name, s.range, s.hide.len(), s.show.len())];
    Ok(Some(FilterEdited {
        bytes,
        scope,
        applied,
        patch: FilterPatch {
            sheet: name,
            index,
            part,
            filter,
            hidden: rows.hidden,
            shown: rows.shown,
            inserted: rows.inserted,
            bytes_before,
            bytes_after: size,
        },
        timings,
    }))
}

// -------------------------------------------------------------------------------------------
// The rows

/// The row tag work of a splice: rows to hide (0-based), rows to show, and what was done.
struct RowSplice<'a> {
    hide: &'a BTreeSet<u32>,
    show: &'a BTreeSet<u32>,
    /// Rows to hide not met yet, in order (to insert the missing ones).
    todo: std::iter::Peekable<std::collections::btree_set::Iter<'a, u32>>,
    hidden: Vec<u32>,
    shown: Vec<u32>,
    inserted: Vec<u32>,
}

impl<'a> RowSplice<'a> {
    fn new(hide: &'a BTreeSet<u32>, show: &'a BTreeSet<u32>) -> Self {
        Self {
            hide,
            show,
            todo: hide.iter().peekable(),
            hidden: vec![],
            shown: vec![],
            inserted: vec![],
        }
    }

    /// The empty hidden rows to insert before 0-based row `before` (all with `None`).
    fn missing(&mut self, before: Option<u32>) -> Vec<Vec<u8>> {
        let mut out = vec![];
        while let Some(&&h) = self.todo.peek() {
            if before.is_some_and(|b| h >= b) {
                break;
            }
            self.todo.next();
            self.inserted.push(h);
            self.hidden.push(h);
            out.push(format!(r#"<row r="{}" hidden="1"/>"#, h + 1).into_bytes());
        }
        out
    }

    /// The bytes that replace row tag `tag` of 1-based row `r`, rows inserted before it
    /// first.
    fn row(&mut self, r: u32, tag: &[u8]) -> Vec<Vec<u8>> {
        let r0 = r - 1;
        let mut out = self.missing(Some(r0));
        if self.todo.peek() == Some(&&r0) {
            self.todo.next();
        }
        let was = row_hidden(tag);
        let new = if self.hide.contains(&r0) {
            if !was {
                self.hidden.push(r0);
            }
            set_hidden(tag, true)
        } else if self.show.contains(&r0) {
            if was {
                self.shown.push(r0);
            }
            set_hidden(tag, false)
        } else {
            None
        };
        out.push(new.unwrap_or_else(|| tag.to_vec()));
        out
    }

    /// The rows to insert before `</sheetData>`.
    fn rest(&mut self) -> Vec<Vec<u8>> {
        self.missing(None)
    }
}

/// An attribute of a start tag: where its leading whitespace, name and value are.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TagAttr {
    /// Start of the whitespace before the name.
    pub ws: usize,
    /// The name.
    pub name: (usize, usize),
    /// The value, between its quotes.
    pub val: (usize, usize),
}

/// The attributes of start tag `tag` (`<name …>` or `<name …/>`); `None` when it does not
/// read as one.
pub(crate) fn tag_attrs(tag: &[u8]) -> Option<Vec<TagAttr>> {
    let n = tag.len();
    if n < 3 || tag[0] != b'<' || tag[n - 1] != b'>' {
        return None;
    }
    let end = if tag[n - 2] == b'/' { n - 2 } else { n - 1 };
    let mut i = 1;
    while i < end && !tag[i].is_ascii_whitespace() {
        i += 1;
    }
    let mut out = vec![];
    loop {
        let ws = i;
        while i < end && tag[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= end {
            return Some(out);
        }
        if i == ws {
            return None;
        }
        let ns = i;
        while i < end && tag[i] != b'=' && !tag[i].is_ascii_whitespace() {
            i += 1;
        }
        let ne = i;
        while i < end && tag[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= end || tag[i] != b'=' {
            return None;
        }
        i += 1;
        while i < end && tag[i].is_ascii_whitespace() {
            i += 1;
        }
        let q = *tag.get(i)?;
        if q != b'"' && q != b'\'' {
            return None;
        }
        let vs = i + 1;
        let ve = vs + tag[vs..end].iter().position(|&b| b == q)?;
        out.push(TagAttr {
            ws,
            name: (ns, ne),
            val: (vs, ve),
        });
        i = ve + 1;
    }
}

/// The value of attribute `key` of start tag `tag`.
pub(crate) fn tag_attr<'t>(tag: &'t [u8], key: &[u8]) -> Option<&'t [u8]> {
    tag_attrs(tag)?
        .into_iter()
        .find(|a| &tag[a.name.0..a.name.1] == key)
        .map(|a| &tag[a.val.0..a.val.1])
}

/// Whether a `<row>` start tag hides its row.
pub(crate) fn row_hidden(tag: &[u8]) -> bool {
    matches!(tag_attr(tag, b"hidden"), Some(b"1" | b"true"))
}

/// `tag` with `hidden="1"` (`hide`) or without its `hidden` attribute; `None` when it
/// already is so.
fn set_hidden(tag: &[u8], hide: bool) -> Option<Vec<u8>> {
    let attrs = tag_attrs(tag)?;
    let at = attrs.iter().find(|a| &tag[a.name.0..a.name.1] == b"hidden");
    match (at, hide) {
        (Some(a), true) => {
            if &tag[a.val.0..a.val.1] == b"1" {
                return None;
            }
            let mut out = tag[..a.val.0].to_vec();
            out.push(b'1');
            out.extend_from_slice(&tag[a.val.1..]);
            Some(out)
        }
        (Some(a), false) => {
            let mut out = tag[..a.ws].to_vec();
            out.extend_from_slice(&tag[a.val.1 + 1..]);
            Some(out)
        }
        (None, true) => {
            let n = tag.len();
            let end = if tag[n - 2] == b'/' { n - 2 } else { n - 1 };
            let mut out = tag[..end].to_vec();
            out.extend_from_slice(br#" hidden="1""#);
            out.extend_from_slice(&tag[end..]);
            Some(out)
        }
        (None, false) => None,
    }
}

// -------------------------------------------------------------------------------------------
// The tail: the autoFilter element

/// A child of the worksheet after `sheetData`: its local name and byte span in the tail.
pub(super) struct Child {
    pub(super) name: String,
    pub(super) span: (usize, usize),
}

/// The children of the worksheet in `tail` (which starts with `</sheetData>`) and where its
/// end tag starts; `None` for a prefixed child or a tail that does not read.
pub(super) fn tail_children(tail: &[u8]) -> Option<(Vec<Child>, usize)> {
    let close = b"</sheetData>";
    let from = if tail.starts_with(close) {
        close.len()
    } else {
        let gt = tail.iter().position(|&b| b == b'>')?;
        gt + 1
    };
    let mut reader = quick_xml::Reader::from_reader(&tail[from..]);
    let cfg = reader.config_mut();
    cfg.trim_text(false);
    cfg.check_end_names = false;
    cfg.allow_unmatched_ends = true;
    let mut kids = vec![];
    let mut depth = 0usize;
    let mut open: Option<(String, usize)> = None;
    loop {
        let before = from + reader.buffer_position() as usize;
        let ev = reader.read_event().ok()?;
        let after = from + reader.buffer_position() as usize;
        let local = |raw: &[u8]| -> Option<String> {
            if raw.contains(&b':') {
                return None;
            }
            Some(String::from_utf8_lossy(raw).into_owned())
        };
        match ev {
            Event::Start(e) => {
                if depth == 0 {
                    open = Some((local(e.name().as_ref().as_bytes())?, before));
                }
                depth += 1;
            }
            Event::Empty(e) => {
                if depth == 0 {
                    kids.push(Child {
                        name: local(e.name().as_ref().as_bytes())?,
                        span: (before, after),
                    });
                }
            }
            Event::End(_) => {
                if depth == 0 {
                    return Some((kids, before));
                }
                depth -= 1;
                if depth == 0 {
                    let (name, start) = open.take()?;
                    kids.push(Child {
                        name,
                        span: (start, after),
                    });
                }
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

fn serialize(e: &El) -> Vec<u8> {
    let mut s = String::new();
    xml::write_el(e, &mut s);
    s.into_bytes()
}

/// The span of the sheet's own `<autoFilter>` in `tail`, if it has one, and where a new one
/// goes (its schema position).
pub(crate) fn filter_span(tail: &[u8]) -> Option<(Option<(usize, usize)>, usize)> {
    let (kids, end) = tail_children(tail)?;
    let own = kids.iter().find(|k| k.name == "autoFilter").map(|k| k.span);
    let at = kids
        .iter()
        .find(|k| AFTER_FILTER.contains(&k.name.as_str()) || AFTER_CF.contains(&k.name.as_str()))
        .map_or(end, |k| k.span.0);
    Some((own, at))
}

/// `tail` with the filter written as the engine writes it (see
/// [`super::Workbook::set_auto_filter`]), and the filter read back from the written element.
/// `Ok(None)`: a tail the splice does not read.
fn rewrite_tail(
    tail: &[u8],
    range: Option<Rect>,
    set: &[FilterColumn],
    clear: &[u32],
) -> EResult<Option<(Vec<u8>, Option<AutoFilter>)>> {
    let Some((own, at)) = filter_span(tail) else {
        return Ok(None);
    };
    let Some(range) = range else {
        return Ok(Some(match own {
            Some((a, b)) => ([&tail[..a], &tail[b..]].concat(), None),
            None => (tail.to_vec(), None),
        }));
    };
    let mut root = El::new("worksheet");
    if let Some((a, b)) = own {
        let old = xml::parse(&tail[a..b]).map_err(|e| format!("autoFilter: {e}"))?;
        root.children.push(Node::El(old.root));
    }
    write_filter(&mut root, range, set, clear, &[]);
    let af = root.child("autoFilter").ok_or("autoFilter not written")?;
    let bytes = serialize(af);
    let back = filter_of(af);
    let (a, b) = own.unwrap_or((at, at));
    Ok(Some(([&tail[..a], &bytes[..], &tail[b..]].concat(), back)))
}

// -------------------------------------------------------------------------------------------
// The stream

/// A piece of a worksheet part read as a stream (see [`walk_sheet`]).
pub(crate) enum Piece<'a> {
    /// Bytes to keep: the head up to the end of `<sheetData>`'s start tag, then what lies
    /// between `<row>` start tags (the rows' cells and end tags).
    Bytes(&'a [u8]),
    /// A `<row>` start tag (or an empty `<row/>`), with its 1-based number.
    Row {
        /// The row number.
        r: u32,
        /// The tag, `<` to `>`.
        tag: &'a [u8],
    },
    /// The rest of the part, from `</sheetData>` to the end.
    Tail(&'a [u8]),
}

/// The read buffer of [`walk_sheet`].
struct Buf<R> {
    src: R,
    buf: Vec<u8>,
    pos: usize,
    eof: bool,
    total: u64,
    limit: u64,
}

impl<R: Read> Buf<R> {
    /// Reads more after dropping what lies before `pos` (indices from before the call are
    /// off by the old `pos`: callers set `pos` first and index from it after).
    fn fill(&mut self) -> EResult<()> {
        if self.pos > 0 {
            self.buf.drain(..self.pos);
            self.pos = 0;
        }
        let n = self.buf.len();
        self.buf.resize(n + READ, 0);
        let mut got = 0;
        while got < READ {
            match self.src.read(&mut self.buf[n + got..]) {
                Ok(0) => {
                    self.eof = true;
                    break;
                }
                Ok(k) => got += k,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(format!("sheet part: {e}")),
            }
        }
        self.buf.truncate(n + got);
        self.total += got as u64;
        if self.total > self.limit {
            return Err("sheet part: too large".into());
        }
        Ok(())
    }
}

/// The index of the `>` that ends the tag starting at `from`, outside quotes.
fn tag_end(buf: &[u8], from: usize) -> Option<usize> {
    let mut q = 0u8;
    for (i, &b) in buf.iter().enumerate().skip(from) {
        if q != 0 {
            if b == q {
                q = 0;
            }
        } else if b == b'"' || b == b'\'' {
            q = b;
        } else if b == b'>' {
            return Some(i);
        }
    }
    None
}

fn delim(b: Option<&u8>) -> bool {
    matches!(b, Some(b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/'))
}

/// Reads a worksheet part from `src` as a stream and hands its pieces to `on`, in order:
/// joined, they are the part. `Ok(None)` (after any number of pieces) when the part is not
/// one the splice reads: no unprefixed `<sheetData>` with content, a `<row>` without a number
/// or out of order, a head or tail past their caps. `Ok(Some(n))`: the part had `n` bytes.
pub(crate) fn walk_sheet<R: Read>(
    src: R,
    limit: u64,
    mut on: impl FnMut(Piece<'_>) -> EResult<()>,
) -> EResult<Option<u64>> {
    let mut b = Buf {
        src,
        buf: Vec::with_capacity(2 * READ),
        pos: 0,
        eof: false,
        total: 0,
        limit,
    };
    // The head, up to the end of `<sheetData …>`.
    const SD: &[u8] = b"<sheetData";
    let mut from = 0usize;
    loop {
        let hay = &b.buf[b.pos + from..];
        if let Some(i) = hay.windows(SD.len()).position(|w| w == SD) {
            let at = b.pos + from + i;
            let Some(&next) = b.buf.get(at + SD.len()) else {
                if b.eof {
                    return Ok(None);
                }
                b.fill()?;
                continue;
            };
            if !delim(Some(&next)) {
                from = at + 1 - b.pos;
                continue;
            }
            match tag_end(&b.buf, at) {
                Some(k) => {
                    if b.buf[k - 1] == b'/' {
                        return Ok(None);
                    }
                    on(Piece::Bytes(&b.buf[b.pos..=k]))?;
                    b.pos = k + 1;
                    break;
                }
                None if b.eof => return Ok(None),
                None => {
                    b.fill()?;
                    continue;
                }
            }
        }
        if b.buf.len() - b.pos > MAX_HEAD || b.eof {
            return Ok(None);
        }
        from = (b.buf.len() - b.pos).saturating_sub(SD.len());
        b.fill()?;
    }
    // The rows.
    let mut j = b.pos;
    let mut last = 0u32;
    loop {
        let Some(d) = b.buf[j..].iter().position(|&c| c == b'<') else {
            if b.buf.len() > b.pos {
                on(Piece::Bytes(&b.buf[b.pos..]))?;
            }
            b.pos = b.buf.len();
            if b.eof {
                return Ok(None);
            }
            b.fill()?;
            j = b.pos;
            continue;
        };
        let lt = j + d;
        if b.buf.len() - lt < 12 && !b.eof {
            if lt > b.pos {
                on(Piece::Bytes(&b.buf[b.pos..lt]))?;
            }
            b.pos = lt;
            b.fill()?;
            j = b.pos;
            continue;
        }
        let rest = &b.buf[lt..];
        if rest.starts_with(b"</sheetData") {
            if lt > b.pos {
                on(Piece::Bytes(&b.buf[b.pos..lt]))?;
            }
            b.pos = lt;
            break;
        }
        if !(rest.starts_with(b"<row") && delim(rest.get(4))) {
            j = lt + 1;
            continue;
        }
        let Some(k) = tag_end(&b.buf, lt) else {
            if b.eof || b.buf.len() - lt > MAX_TAG {
                return Ok(None);
            }
            if lt > b.pos {
                on(Piece::Bytes(&b.buf[b.pos..lt]))?;
            }
            b.pos = lt;
            b.fill()?;
            j = b.pos;
            continue;
        };
        if lt > b.pos {
            on(Piece::Bytes(&b.buf[b.pos..lt]))?;
        }
        let tag = &b.buf[lt..=k];
        let Some(r) = tag_attr(tag, b"r")
            .and_then(|v| std::str::from_utf8(v).ok())
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|&r| r > last && r <= 1_048_576)
        else {
            return Ok(None);
        };
        last = r;
        on(Piece::Row { r, tag })?;
        b.pos = k + 1;
        j = b.pos;
    }
    // The tail.
    while !b.eof {
        if b.buf.len() - b.pos > MAX_TAIL {
            return Ok(None);
        }
        b.fill()?;
    }
    if b.buf.len() - b.pos > MAX_TAIL {
        return Ok(None);
    }
    on(Piece::Tail(&b.buf[b.pos..]))?;
    Ok(Some(b.total))
}

#[cfg(test)]
#[path = "filter_patch_tests.rs"]
mod tests;
