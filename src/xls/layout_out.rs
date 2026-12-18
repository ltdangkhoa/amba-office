//! Column widths, row heights and frozen panes saved back into a `.xls` (BIN2).
//!
//! The layout of each sheet is read from the xlsx twin before and after the edit (both
//! written by the same converter, so an unchanged sheet compares equal) and only what
//! changed is re-encoded:
//!
//! - columns: the sheet's COLINFO records ([MS-XLS] 2.4.53) are regenerated from the edited
//!   widths (`coldx` in 1/256 of a character), keeping each column's format, outline and
//!   other flags;
//! - rows: the ROW record ([MS-XLS] 2.4.221) of a resized row gets `miyRw` in twips with
//!   `fUnsynced` (custom height) and `fDyZero` (hidden); a row without one gets one;
//! - frozen panes: WINDOW2 ([MS-XLS] 2.4.346) `fFrozen`/`fFrozenNoSplit` and a PANE record
//!   ([MS-XLS] 2.4.189); the sheet's SELECTION records, which name panes, are dropped so
//!   Excel selects A1 in the new panes.
//!
//! A row the edit grew to an automatic height (`ht` without `customHeight`) is saved with
//! that height as a custom one, so it shows when the file opens again.
//!
//! Row heights are not declared in the edit scope (the OOXML gate does not model them), so
//! they are found by this comparison; the binary gate compares the saved layout with the
//! twin's.

use std::collections::BTreeMap;
use std::io::Cursor;

use crate::xlsx::size_patch::{find_tag, tag_attrs, tag_end};

pub(crate) const COLINFO: u16 = 0x007D;
pub(crate) const WINDOW2: u16 = 0x023E;
pub(crate) const PANE: u16 = 0x0041;
pub(crate) const SELECTION: u16 = 0x001D;
const SCL: u16 = 0x00A0;
const PLV: u16 = 0x088B;

/// One column as the twin shows it: width in characters, format, hidden.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Col {
    pub width: f64,
    pub style: u16,
    pub hidden: bool,
}

/// One row's size: custom height in points (`None`: automatic) and hidden.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Row {
    pub height: Option<f64>,
    pub hidden: bool,
}

/// A sheet's layout in the twin.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Layout {
    /// Columns A..IV with a `<col>` entry.
    pub cols: BTreeMap<u16, Col>,
    /// Columns past IV that have an entry (they cannot be saved to `.xls`).
    pub cols_beyond: bool,
    /// Rows with a custom height or hidden.
    pub rows: BTreeMap<u32, Row>,
    /// Frozen (columns, rows).
    pub frozen: Option<(u32, u32)>,
}

fn attr<'a>(attrs: &'a [(Vec<u8>, Vec<u8>)], key: &[u8]) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == key)
        .and_then(|(_, v)| std::str::from_utf8(v).ok())
}

fn truthy(v: Option<&str>) -> bool {
    matches!(v, Some("1" | "true"))
}

/// Each start tag `<name ...>` in `xml[from..to]`, as attributes.
fn tags(xml: &[u8], name: &[u8], from: usize, to: usize) -> Vec<Vec<(Vec<u8>, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut at = from;
    while let Some(s) = find_tag(xml, name, at).filter(|&s| s < to) {
        let Some(e) = tag_end(xml, s) else { break };
        if let Ok((a, _)) = tag_attrs(&xml[s..e]) {
            out.push(a);
        }
        at = e;
    }
    out
}

/// The layout of a worksheet part.
pub(crate) fn read(xml: &[u8]) -> Layout {
    let mut l = Layout::default();
    let data = find_tag(xml, b"sheetData", 0).unwrap_or(xml.len());
    if let Some(p) = tags(xml, b"pane", 0, data).first() {
        if matches!(attr(p, b"state"), Some("frozen" | "frozenSplit")) {
            let n = |k: &[u8]| {
                attr(p, k)
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(0.0) as u32
            };
            let (x, y) = (n(b"xSplit"), n(b"ySplit"));
            l.frozen = (x > 0 || y > 0).then_some((x, y));
        }
    }
    for c in tags(xml, b"col", 0, data) {
        let n = |k: &[u8]| attr(&c, k).and_then(|v| v.parse::<u32>().ok());
        let (Some(min), Some(max)) = (n(b"min"), n(b"max")) else {
            continue;
        };
        let col = Col {
            width: attr(&c, b"width")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0),
            style: n(b"style").unwrap_or(0) as u16,
            hidden: truthy(attr(&c, b"hidden")),
        };
        for k in min.max(1)..=max {
            if k > 256 {
                l.cols_beyond = true;
                break;
            }
            l.cols.insert((k - 1) as u16, col);
        }
    }
    for r in tags(xml, b"row", data, xml.len()) {
        let Some(n) = attr(&r, b"r").and_then(|v| v.parse::<u32>().ok()) else {
            continue;
        };
        // The converters write `ht` only with `customHeight`; an automatic height the edit
        // grew (a line break typed into a cell) has `ht` alone and is saved as a custom one.
        let height = attr(&r, b"ht").and_then(|v| v.parse::<f64>().ok());
        let hidden = truthy(attr(&r, b"hidden"));
        if height.is_some() || hidden {
            l.rows.insert(n - 1, Row { height, hidden });
        }
    }
    l
}

/// The layout of sheet `index` in an xlsx package (empty when it has no worksheet part).
pub(crate) fn of_sheet(xlsx: &[u8], part: Option<&str>) -> Layout {
    let Some(part) = part else {
        return Layout::default();
    };
    let Ok(mut zip) = zip::ZipArchive::new(Cursor::new(xlsx)) else {
        return Layout::default();
    };
    let limits = crate::zip_limits::Limits::default();
    let xml = match zip.by_name(part) {
        Ok(mut f) => crate::zip_limits::read_entry_limited(&mut f, &limits, &mut 0).ok(),
        Err(_) => None,
    };
    xml.map_or_else(Layout::default, |x| read(&x))
}

/// Two row sizes Excel shows the same way (heights to a twip; a hidden row's height aside).
fn same_row(a: Option<&Row>, b: Option<&Row>) -> bool {
    let norm = |r: Option<&Row>| {
        r.map_or((None, false), |r| {
            let h = if r.hidden {
                None
            } else {
                r.height.map(|h| (h * 20.0).round() as i64)
            };
            (h, r.hidden)
        })
    };
    norm(a) == norm(b)
}

/// A column format as `.xls` stores it: COLINFO's `ixfe` must name a cell XF, so the xlsx
/// default (0) is the BIFF8 default cell format 15.
fn cell_xf(style: u16) -> u16 {
    if style == 0 {
        15
    } else {
        style
    }
}

fn same_col(a: Option<&Col>, b: Option<&Col>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            cell_xf(a.style) == cell_xf(b.style)
                && a.hidden == b.hidden
                && (a.hidden || (a.width * 256.0).round() == (b.width * 256.0).round())
        }
        _ => false,
    }
}

/// What changed in one sheet's layout.
#[derive(Debug, Default)]
pub(crate) struct Change {
    /// The new columns when any changed.
    pub cols: Option<BTreeMap<u16, Col>>,
    /// Rows whose size changed, with the new size (`None`: back to default).
    pub rows: BTreeMap<u16, Option<Row>>,
    /// The new frozen panes when they changed.
    pub frozen: Option<Option<(u16, u16)>>,
    /// The new merged ranges `[r1, r2, c1, c2]` when they changed.
    pub merges: Option<Vec<[u16; 4]>>,
}

impl Change {
    pub fn is_empty(&self) -> bool {
        self.cols.is_none()
            && self.rows.is_empty()
            && self.frozen.is_none()
            && self.merges.is_none()
    }
}

/// Differences between `before` and `after`; `Err` names what `.xls` cannot hold.
pub(crate) fn diff(before: &Layout, after: &Layout) -> Result<Change, &'static str> {
    let mut c = Change::default();
    let mut keys: Vec<u16> = before
        .cols
        .keys()
        .chain(after.cols.keys())
        .copied()
        .collect();
    keys.sort_unstable();
    keys.dedup();
    if keys
        .iter()
        .any(|k| !same_col(before.cols.get(k), after.cols.get(k)))
    {
        if after.cols_beyond && !before.cols_beyond {
            return Err("a column past IV, beyond the Excel 97-2003 grid");
        }
        c.cols = Some(after.cols.clone());
    }
    let mut rows: Vec<u32> = before
        .rows
        .keys()
        .chain(after.rows.keys())
        .copied()
        .collect();
    rows.sort_unstable();
    rows.dedup();
    for r in rows {
        let (a, b) = (before.rows.get(&r), after.rows.get(&r));
        if !same_row(a, b) {
            let r =
                u16::try_from(r).map_err(|_| "a row past 65536, beyond the Excel 97-2003 grid")?;
            c.rows.insert(r, b.copied());
        }
    }
    if before.frozen != after.frozen {
        c.frozen = Some(match after.frozen {
            None => None,
            Some((x, y)) if x <= 255 && y <= 65535 => Some((x as u16, y as u16)),
            Some(_) => return Err("frozen panes beyond the Excel 97-2003 grid"),
        });
    }
    Ok(c)
}

/// The COLINFO records for `cols`; `flags` holds each column's original flags.
pub(crate) fn colinfos(cols: &BTreeMap<u16, Col>, flags: &BTreeMap<u16, u16>) -> Vec<u8> {
    let enc = |k: u16, c: &Col| {
        let coldx = (c.width * 256.0).round().clamp(0.0, 65535.0) as u16;
        let base = flags.get(&k).copied().unwrap_or(0x0002);
        (coldx, cell_xf(c.style), (base & !0x0001) | c.hidden as u16)
    };
    let mut out = Vec::new();
    let mut run: Option<(u16, u16, (u16, u16, u16))> = None;
    let flush = |out: &mut Vec<u8>, (first, last, (dx, xf, fl)): (u16, u16, (u16, u16, u16))| {
        let mut b = Vec::with_capacity(12);
        for v in [first, last, dx, xf, fl, 0] {
            b.extend(v.to_le_bytes());
        }
        out.extend(super::biff_write::rec(COLINFO, &b));
    };
    for (&k, c) in cols {
        let e = enc(k, c);
        match run {
            Some((f, l, prev)) if l + 1 == k && prev == e => run = Some((f, k, prev)),
            Some(r) => {
                flush(&mut out, r);
                run = Some((k, k, e));
            }
            None => run = Some((k, k, e)),
        }
    }
    if let Some(r) = run {
        flush(&mut out, r);
    }
    out
}

/// Each column's flags from the COLINFO bodies of a sheet.
pub(crate) fn col_flags(bodies: &[&[u8]]) -> BTreeMap<u16, u16> {
    let u = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let mut out = BTreeMap::new();
    for b in bodies.iter().filter(|b| b.len() >= 10) {
        for k in u(b, 0)..=u(b, 2).min(255) {
            out.insert(k, u(b, 8));
        }
    }
    out
}

/// A ROW record (header included) resized to `size`; `default` is the sheet's default
/// height in twips.
pub(crate) fn resized_row(raw: &[u8], size: Option<Row>, default: u16) -> Vec<u8> {
    let mut out = raw.to_vec();
    if out.len() < 20 {
        return out;
    }
    let mut grbit = u32::from_le_bytes(out[16..20].try_into().unwrap_or([0; 4]));
    let (height, custom, hidden) = match size {
        Some(Row {
            height: Some(h),
            hidden,
        }) => ((h * 20.0).round().clamp(0.0, 8190.0) as u16, true, hidden),
        Some(Row {
            height: None,
            hidden,
        }) => (default, false, hidden),
        None => (default, false, false),
    };
    grbit = (grbit & !0x60) | if hidden { 0x20 } else { 0 } | if custom { 0x40 } else { 0 };
    out[10..12].copy_from_slice(&(height & 0x7FFF).to_le_bytes());
    out[16..20].copy_from_slice(&grbit.to_le_bytes());
    out
}

/// WINDOW2 record bytes with the frozen flags for `frozen`.
pub(crate) fn window2(raw: &[u8], frozen: Option<(u16, u16)>) -> Vec<u8> {
    let mut out = raw.to_vec();
    if out.len() >= 6 {
        let mut g = u16::from_le_bytes([out[4], out[5]]) & !0x0108;
        if frozen.is_some() {
            g |= 0x0108;
        }
        out[4..6].copy_from_slice(&g.to_le_bytes());
    }
    out
}

/// WINDOW2 as Excel writes it for a plain worksheet: gridlines, headers, zeros, outline
/// symbols and the default grid colour.
pub(crate) fn default_window2() -> Vec<u8> {
    let mut b = Vec::with_capacity(18);
    b.extend(0x06B6u16.to_le_bytes());
    b.extend([0u8; 4]);
    b.extend(0x40u32.to_le_bytes());
    b.extend([0u8; 8]);
    super::biff_write::rec(WINDOW2, &b)
}

/// The PANE record for frozen `(cols, rows)`.
pub(crate) fn pane((x, y): (u16, u16)) -> Vec<u8> {
    let act: u8 = match (x > 0, y > 0) {
        (true, true) => 0,
        (true, false) => 1,
        _ => 2,
    };
    let mut b = Vec::with_capacity(10);
    for v in [x, y, y, x] {
        b.extend(v.to_le_bytes());
    }
    b.extend([act, 0]);
    super::biff_write::rec(PANE, &b)
}

/// Records that may sit between WINDOW2 and PANE.
pub(crate) fn before_pane(id: u16) -> bool {
    matches!(id, SCL | PLV)
}

/// Records whose order Excel keeps before MERGEDCELLS: WINDOW2, PLV, SCL, PANE, SELECTION.
const WINDOW_GROUP: [u16; 5] = [WINDOW2, PLV, SCL, PANE, SELECTION];
const MERGEDCELLS: u16 = 0x00E5;

/// Is `id` one of the sheet view records MERGEDCELLS follows?
pub(crate) fn in_window_group(id: u16) -> bool {
    WINDOW_GROUP.contains(&id)
}

/// MERGEDCELLS records for `merges` (at most 1026 ranges per record).
pub(crate) fn merged_cells(merges: &[[u16; 4]]) -> Vec<u8> {
    let mut out = Vec::new();
    for chunk in merges.chunks(1026) {
        let mut body = (chunk.len() as u16).to_le_bytes().to_vec();
        for m in chunk {
            for v in m {
                body.extend(v.to_le_bytes());
            }
        }
        out.extend(super::biff_write::rec(MERGEDCELLS, &body));
    }
    out
}

/// The merged ranges of sheet `name` in an xlsx package, sorted.
pub(crate) fn merges_of(book: &crate::xlsx::read::Workbook, name: &str) -> Vec<[u16; 4]> {
    let Ok(sheet) = book.sheet(name, crate::xlsx::read::Formulas::Cached) else {
        return Vec::new();
    };
    let clip = |v: u32| v.min(u16::MAX as u32) as u16;
    let mut out: Vec<[u16; 4]> = sheet
        .merges()
        .iter()
        .map(|m| {
            [
                clip(m.first_row),
                clip(m.last_row),
                clip(m.first_col),
                clip(m.last_col),
            ]
        })
        .collect();
    out.sort_unstable();
    out
}
