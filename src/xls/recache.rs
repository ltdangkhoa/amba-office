//! Fresh cached results for formulas the edit did not write (BIN2).
//!
//! An edit recalculates the xlsx twin ([`crate::xlsx::recalc`]), so a total that depends on an
//! edited cell gets a new cached value there. Readers that do not calculate (our own viewer,
//! previews, LibreOffice with its default settings) show the cached value of a `.xls`, so the
//! save writes those values back: each FORMULA whose result changed keeps its record and
//! tokens and gets the new 8-byte value, and its STRING record when the result is text.
//!
//! Where the evaluator could not compute a cell the twin keeps the old value. For those the
//! save also asks Excel to recalculate the whole workbook on load: [MS-XLS] 2.4.219 RecalcId
//! (`dwBuild`): "If the value is less than the recalculation engine identifier associated
//! with the application, the application will recalculate the results of all formulas on
//! this workbook immediately after loading the file". [`force_recalc`] sets it to 0. A file
//! without a RecalcId record is already recalculated on load by Excel 2007 and later, as
//! written by an older engine, so nothing is added then.

use std::collections::{BTreeMap, HashMap};

use super::biff_write::{self as bw, Cached};
use super::save::Raw;
use crate::xlsx::read::{Formulas, Value, Workbook};

/// The RecalcId record ([MS-XLS] 2.4.219): `rt`, `reserved`, `dwBuild`.
pub(crate) const RECALCID: u16 = 0x01C1;

/// A twin cell's value as a FORMULA cached result.
pub(crate) fn cached_of(v: &Value<'_>) -> Cached {
    match v {
        Value::Number(n) => Cached::Number(*n),
        Value::DateTime(d) => Cached::Number(d.serial),
        Value::Text(s) => Cached::Text(s.to_string()),
        Value::Bool(b) => Cached::Bool(*b),
        Value::Error(e) => Cached::Error(super::formula::error_code(e)),
        Value::Empty => Cached::Empty,
    }
}

/// Text results longer than this are cut by [`bw::string_record`], as Excel 97-2003 does.
const MAX_TEXT: usize = 255;

/// Two cached results a reader shows the same way (an empty text equals no value).
pub(crate) fn same(a: &Cached, b: &Cached) -> bool {
    let norm = |c: &Cached| match c {
        Cached::Text(s) if s.is_empty() => Cached::Empty,
        Cached::Text(s) if s.chars().count() > MAX_TEXT => {
            Cached::Text(s.chars().take(MAX_TEXT).collect())
        }
        other => other.clone(),
    };
    match (norm(a), norm(b)) {
        (Cached::Number(x), Cached::Number(y)) => x == y || (x.is_nan() && y.is_nan()),
        (x, y) => x == y,
    }
}

/// The cached result of every formula cell on each sheet of the twin, by sheet name.
pub(crate) fn fresh(twin: &Workbook) -> HashMap<String, BTreeMap<(u16, u16), Cached>> {
    let mut out = HashMap::new();
    for name in twin.sheet_names() {
        let Ok(sheet) = twin.sheet(&name, Formulas::Cached) else {
            continue;
        };
        let cells: BTreeMap<(u16, u16), Cached> = sheet
            .cells()
            .filter(|c| c.formula.is_some() && c.row <= 0xFFFF && c.col <= 0xFF)
            .map(|c| ((c.row as u16, c.col as u16), cached_of(&c.value)))
            .collect();
        if !cells.is_empty() {
            out.insert(name, cells);
        }
    }
    out
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([
        b.get(i).copied().unwrap_or(0),
        b.get(i + 1).copied().unwrap_or(0),
    ])
}

/// A STRING record body as text (`None` when damaged).
fn string_body(body: &[u8]) -> Option<String> {
    let n = u16_at(body, 0) as usize;
    let wide = body.get(2)? & 1 == 1;
    let chars = body.get(3..)?;
    if wide {
        let u: Vec<u16> = chars
            .get(..n * 2)?
            .chunks(2)
            .map(|c| u16_at(c, 0))
            .collect();
        Some(String::from_utf16_lossy(&u))
    } else {
        Some(chars.get(..n)?.iter().map(|&b| b as char).collect())
    }
}

/// The cached result stored by the FORMULA record body `body`; `string` is the body of the
/// STRING record that follows it, if any.
fn stored(body: &[u8], string: Option<&[u8]>) -> Option<Cached> {
    let v = body.get(6..14)?;
    if v[6..8] != [0xFF, 0xFF] {
        return Some(Cached::Number(f64::from_le_bytes(v.try_into().ok()?)));
    }
    Some(match v[0] {
        0 => Cached::Text(string_body(string?)?),
        1 => Cached::Bool(v[2] != 0),
        2 => Cached::Error(v[2]),
        _ => Cached::Empty,
    })
}

/// The formula cells of a sheet substream whose stored result differs from `fresh`.
pub(crate) fn stale(
    stream: &[u8],
    recs: &[Raw],
    fresh: &BTreeMap<(u16, u16), Cached>,
) -> BTreeMap<(u16, u16), Cached> {
    let mut out = BTreeMap::new();
    for (i, r) in recs.iter().enumerate() {
        if r.id != bw::FORMULA || r.depth != 1 {
            continue;
        }
        let body = r.body(stream);
        let key = (u16_at(body, 0), u16_at(body, 2));
        let Some(new) = fresh.get(&key) else {
            continue;
        };
        let string = recs[i + 1..]
            .iter()
            .take_while(|n| matches!(n.id, bw::STRING | 0x04BC | 0x0221 | 0x0236))
            .find(|n| n.id == bw::STRING)
            .map(|n| n.body(stream));
        if !stored(body, string).is_some_and(|old| same(&old, new)) {
            out.insert(key, new.clone());
        }
    }
    out
}

/// A cell-table entry (a FORMULA and its followers) with its cached result set to `cached`.
/// The formula record keeps its flags and tokens; the old STRING (and its CONTINUEs) is
/// replaced by one for a text result, after any SHRFMLA/ARRAY/TABLE.
pub(crate) fn recached(entry: &[u8], cached: &Cached) -> Vec<u8> {
    let mut out = Vec::with_capacity(entry.len() + 16);
    let mut at = 0;
    let mut in_string = false;
    while at + 4 <= entry.len() {
        let id = u16_at(entry, at);
        let end = (at + 4 + u16_at(entry, at + 2) as usize).min(entry.len());
        match id {
            bw::FORMULA => {
                let mut rec = entry[at..end].to_vec();
                if rec.len() >= 18 {
                    rec[10..18].copy_from_slice(&bw::cached_value(cached));
                }
                out.extend(rec);
            }
            bw::STRING => in_string = true,
            bw::CONTINUE if in_string => {}
            _ => {
                in_string = false;
                out.extend_from_slice(&entry[at..end]);
            }
        }
        at = end;
    }
    if let Cached::Text(s) = cached {
        if !s.is_empty() {
            out.extend(bw::string_record(s));
        }
    }
    out
}

/// Sets RecalcId's `dwBuild` to 0 in the globals substream `globals` of `stream`, so Excel
/// recalculates every formula on load (see the module doc).
pub(crate) fn force_recalc(stream: &mut [u8], globals: &[Raw]) {
    for r in globals
        .iter()
        .filter(|r| r.id == RECALCID && r.end - r.start >= 12)
    {
        stream[r.start + 8..r.start + 12].copy_from_slice(&0u32.to_le_bytes());
    }
}
