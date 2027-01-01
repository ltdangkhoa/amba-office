//! Scoped verification gate of a column/row resize spliced into a worksheet
//! ([`crate::xlsx::size_patch`]).
//!
//! The full gate ([`crate::gate::verify_xlsx_edit`]) loads both workbooks into the verifier
//! model, which costs seconds on a sheet of two million styled cells. A resize may change
//! only that sheet's `<cols>` and the size attributes of its resized `<row>` tags, so this
//! gate checks exactly that, independently of the code that wrote it:
//! - **package**: same entries in the same order; every other entry byte-identical
//!   (compressed data, method and CRC); the sheet entry inflates to the declared XML;
//! - **head**: everything before `<sheetData` other than `<cols>` is unchanged; the new
//!   `<cols>` is well-formed, its spans ascending and in range; per column, the declared
//!   ones have the declared width (`customWidth`, `hidden` at 0) and keep their other
//!   attributes, all others are unchanged;
//! - **rows**: outside the row start tags nothing changed; a changed tag is a declared row,
//!   well-formed, and differs from the original only in `ht`, `customHeight` and `hidden` as
//!   the declared height asks.
//!
//! [`verify_hidden_patch`] checks in the same way that rows or columns were hidden or shown
//! ([`crate::xlsx::hide_lines`]): there only `hidden` may change, and a size of 0 may go.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use zip::ZipArchive;

use crate::gate::GateReport;
use crate::verifier::wellformed;
use crate::xlsx::hide_lines::HiddenLines;
use crate::xlsx::size_patch::{find_tag, sheet_head, tag_attrs, tag_end};

type Attrs = BTreeMap<Vec<u8>, Vec<u8>>;

/// Checks a size patch: `orig_zip`/`out_zip` the packages, `part` the worksheet entry,
/// `orig_xml`/`out_xml` its text before and after, `cols` the 0-based columns and widths,
/// `rows` the 0-based rows and heights (`None`: automatic) the patch declared.
pub fn verify_size_patch(
    orig_zip: &[u8],
    out_zip: &[u8],
    part: &str,
    orig_xml: &[u8],
    out_xml: &[u8],
    cols: &[(u32, f64)],
    rows: &[(u32, Option<f64>)],
) -> GateReport {
    let declared: BTreeMap<u32, f64> = cols.iter().map(|&(c, w)| (c + 1, w)).collect();
    let heights: BTreeMap<u32, Option<f64>> = rows.iter().map(|&(r, h)| (r + 1, h)).collect();
    let col = |col: u32, a: &Attrs, b: &Attrs| match declared.get(&col) {
        Some(w) => check_width(col, a, b, *w),
        None => same_col(col, a, b),
    };
    let want = Want {
        cols: (!cols.is_empty()).then_some(&col),
        row: &|r, a, b| match heights.get(&r) {
            Some(h) => check_height(r, a, b, *h),
            None => Err(format!("row {r} changed")),
        },
    };
    verify(orig_zip, out_zip, part, orig_xml, out_xml, &want)
}

/// Checks that the patch hid (`hidden`) or showed `lines` and did nothing else; the other arguments as
/// for [`verify_size_patch`].
pub fn verify_hidden_patch(
    orig_zip: &[u8],
    out_zip: &[u8],
    part: &str,
    orig_xml: &[u8],
    out_xml: &[u8],
    lines: &HiddenLines,
    hidden: bool,
) -> GateReport {
    let (cols, rows) = match lines {
        HiddenLines::Cols(c) => (Some(c), None),
        HiddenLines::Rows(r) => (None, Some(r)),
    };
    let col = |col: u32, a: &Attrs, b: &Attrs| match cols.is_some_and(|c| c.contains(&(col - 1))) {
        true => check_hidden(
            &format!("column {col}"),
            a,
            b,
            b"width",
            b"customWidth",
            hidden,
        ),
        false => same_col(col, a, b),
    };
    let want = Want {
        cols: cols.is_some().then_some(&col),
        row: &|r, a, b| match rows.is_some_and(|rows| r > 0 && rows.contains(&(r - 1))) {
            true => check_hidden(&format!("row {r}"), a, b, b"ht", b"customHeight", hidden),
            false => Err(format!("row {r} changed")),
        },
    };
    verify(orig_zip, out_zip, part, orig_xml, out_xml, &want)
}

/// Checks one column or row: its number from 1, its attributes before and after.
type Check<'a> = &'a dyn Fn(u32, &Attrs, &Attrs) -> Result<(), String>;

/// What may have changed.
struct Want<'a> {
    /// Asked for every column; absent: `<cols>` is unchanged.
    cols: Option<Check<'a>>,
    /// Asked for every row tag that changed.
    row: Check<'a>,
}

fn verify(
    orig_zip: &[u8],
    out_zip: &[u8],
    part: &str,
    orig_xml: &[u8],
    out_xml: &[u8],
    want: &Want<'_>,
) -> GateReport {
    let mut r = GateReport::default();
    if let Err(e) = check_package(orig_zip, out_zip, part, out_xml, &mut r) {
        r.problems.push(format!("package: {e}"));
    }
    if r.problems.is_empty() {
        let sheet = wellformed::no_new_characters(out_xml, Some(orig_xml))
            .and_then(|()| check_sheet(orig_xml, out_xml, want));
        if let Err(e) = sheet {
            r.problems
                .push(format!("outside the requested change: {e}"));
        }
    }
    r.ok = r.problems.is_empty();
    r
}

fn check_package(
    orig: &[u8],
    out: &[u8],
    part: &str,
    out_xml: &[u8],
    r: &mut GateReport,
) -> Result<(), String> {
    let mut a = ZipArchive::new(Cursor::new(orig))
        .map_err(|e| format!("original is not a zip package: {e}"))?;
    let mut b = ZipArchive::new(Cursor::new(out))
        .map_err(|e| format!("output is not a zip package: {e}"))?;
    if a.len() != b.len() {
        return Err(format!("{} entries instead of {}", b.len(), a.len()));
    }
    r.parts_total = a.len();
    let mut seen = false;
    for i in 0..a.len() {
        let (name, same) = {
            let x = a.by_index_raw(i).map_err(|e| e.to_string())?;
            let name = x.name().map_err(|e| e.to_string())?.to_string();
            let meta = (x.compression(), x.crc32(), x.compressed_size(), x.size());
            let mut xa = Vec::with_capacity(x.compressed_size() as usize);
            let mut x = x;
            x.read_to_end(&mut xa).map_err(|e| e.to_string())?;
            let y = b.by_index_raw(i).map_err(|e| e.to_string())?;
            let y_name = y.name().map_err(|e| e.to_string())?;
            if y_name != name {
                return Err(format!("entry {i} is {y_name} instead of {name}"));
            }
            if name == part {
                (name, None)
            } else {
                let meta_b = (y.compression(), y.crc32(), y.compressed_size(), y.size());
                let mut yb = Vec::with_capacity(y.compressed_size() as usize);
                let mut y = y;
                y.read_to_end(&mut yb).map_err(|e| e.to_string())?;
                (name, Some(meta == meta_b && xa == yb))
            }
        };
        match same {
            Some(true) => r.parts_identical += 1,
            Some(false) => return Err(format!("{name} changed")),
            None => {
                seen = true;
                r.parts_changed.push(name.clone());
                let mut f = b.by_index(i).map_err(|e| e.to_string())?;
                if f.size() != out_xml.len() as u64 {
                    return Err(format!(
                        "{name} has {} bytes, not {}",
                        f.size(),
                        out_xml.len()
                    ));
                }
                let mut got = Vec::with_capacity(out_xml.len());
                // Reading to the end checks the entry's CRC.
                f.read_to_end(&mut got)
                    .map_err(|e| format!("{name} does not inflate: {e}"))?;
                if got != out_xml {
                    return Err(format!("{name} does not hold the patched sheet"));
                }
            }
        }
    }
    if !seen {
        return Err(format!("no entry {part}"));
    }
    Ok(())
}

/// Per 1-based column, the attributes of its `<col>` (min and max left out).
fn col_attrs(fragment: &[u8]) -> Result<Vec<(u32, u32, Attrs)>, String> {
    if fragment.is_empty() {
        return Ok(vec![]);
    }
    let doc = crate::verifier::xml::parse(fragment)
        .map_err(|e| format!("<cols> is not well-formed: {e}"))?;
    let mut spans = Vec::new();
    let mut last = 0u32;
    for c in doc.root.els() {
        if c.local() != "col" {
            return Err(format!("<{}> inside <cols>", c.name));
        }
        let num = |k: &str| c.get(k).and_then(|v| v.trim().parse::<u32>().ok());
        let (Some(min), Some(max)) = (num("min"), num("max")) else {
            return Err("a <col> without min or max".into());
        };
        if min == 0 || max < min || max > 16_384 {
            return Err(format!("<col min={min} max={max}> out of range"));
        }
        if min <= last {
            spans.push((min, max, Attrs::new()));
            // Overlaps are only an error in the output; the original is taken as read.
            spans
                .last_mut()
                .map(|s| s.2.insert(b"#overlap".to_vec(), vec![]));
        }
        last = max;
        let attrs: Attrs = c
            .attrs
            .iter()
            .filter(|(k, _)| k != "min" && k != "max")
            .map(|(k, v)| (k.as_bytes().to_vec(), v.as_bytes().to_vec()))
            .collect();
        spans.push((min, max, attrs));
    }
    Ok(spans)
}

fn attrs_at(spans: &[(u32, u32, Attrs)], col: u32) -> Option<&Attrs> {
    spans
        .iter()
        .rev()
        .find(|(a, b, _)| *a <= col && col <= *b)
        .map(|s| &s.2)
}

fn check_cols(old: &[u8], new: &[u8], check: Check<'_>) -> Result<(), String> {
    let before = col_attrs(old)?;
    let after = col_attrs(new)?;
    if after
        .iter()
        .any(|s| s.2.contains_key(b"#overlap".as_slice()))
    {
        return Err("overlapping <col> spans".into());
    }
    let empty = Attrs::new();
    for col in 1..=16_384u32 {
        let a = attrs_at(&before, col).unwrap_or(&empty);
        let b = attrs_at(&after, col).unwrap_or(&empty);
        check(col, a, b)?;
    }
    Ok(())
}

fn same_col(col: u32, a: &Attrs, b: &Attrs) -> Result<(), String> {
    (a == b)
        .then_some(())
        .ok_or(format!("column {col} changed"))
}

/// The attributes other than `names`.
fn without(m: &Attrs, names: &[&[u8]]) -> Attrs {
    m.iter()
        .filter(|(k, _)| !names.contains(&k.as_slice()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn number(m: &Attrs, k: &[u8]) -> Option<f64> {
    std::str::from_utf8(m.get(k)?).ok()?.trim().parse().ok()
}

fn check_width(col: u32, a: &Attrs, b: &Attrs, w: f64) -> Result<(), String> {
    if number(b, b"width") != Some(w)
        || b.get(b"customWidth".as_slice()).map(Vec::as_slice) != Some(b"1")
    {
        return Err(format!("column {col} does not have width {w}"));
    }
    let hidden = b.get(b"hidden".as_slice()).map(Vec::as_slice);
    if (w == 0.0) != matches!(hidden, Some(b"1" | b"true")) {
        return Err(format!("column {col} hidden flag does not match width {w}"));
    }
    let names: [&[u8]; 3] = [b"width", b"customWidth", b"hidden"];
    if without(a, &names) != without(b, &names) {
        return Err(format!("column {col} changed more than its width"));
    }
    Ok(())
}

/// A row or column that was hidden or shown: `size` and `custom` are the attributes of its size.
fn check_hidden(
    what: &str,
    a: &Attrs,
    b: &Attrs,
    size: &[u8],
    custom: &[u8],
    hidden: bool,
) -> Result<(), String> {
    let is = b.get(b"hidden".as_slice()).map(Vec::as_slice);
    if matches!(is, Some(b"1" | b"true")) != hidden {
        return Err(format!(
            "{what} is not {}",
            if hidden { "hidden" } else { "shown" }
        ));
    }
    // A column that said nothing gets the width it was shown with, and a size of 0 is none.
    let new = a.is_empty() && number(b, size).is_some_and(|w| w > 0.0);
    let was_zero = !hidden && number(a, size) == Some(0.0) && number(b, size) != Some(0.0);
    let names: &[&[u8]] = match (new, was_zero) {
        (true, _) => &[b"hidden", size],
        (_, true) => &[b"hidden", size, custom],
        _ => &[b"hidden"],
    };
    if without(a, names) != without(b, names) {
        return Err(format!("{what} changed more than whether it is hidden"));
    }
    Ok(())
}

fn row_tag_attrs(tag: &[u8]) -> Result<(Attrs, bool), String> {
    let (attrs, empty) = tag_attrs(tag)?;
    let n = attrs.len();
    let map: Attrs = attrs.into_iter().collect();
    if map.len() != n {
        return Err("a <row> tag repeats an attribute".into());
    }
    Ok((map, empty))
}

fn check_row(old: &[u8], new: &[u8], check: Check<'_>) -> Result<(), String> {
    let (a, ea) = row_tag_attrs(old)?;
    let (b, eb) = row_tag_attrs(new)?;
    if ea != eb {
        return Err("a <row> changed between empty and not".into());
    }
    let r = a
        .get(b"r".as_slice())
        .and_then(|v| std::str::from_utf8(v).ok()?.trim().parse::<u32>().ok())
        .ok_or("a changed <row> without r")?;
    check(r, &a, &b)
}

fn check_height(r: u32, a: &Attrs, b: &Attrs, h: Option<f64>) -> Result<(), String> {
    let names: [&[u8]; 3] = [b"ht", b"customHeight", b"hidden"];
    if without(a, &names) != without(b, &names) {
        return Err(format!("row {r} changed more than its height"));
    }
    let get = |k: &[u8]| b.get(k).map(Vec::as_slice);
    let ok = match h {
        Some(0.0) => {
            get(b"hidden") == Some(b"1")
                && get(b"customHeight") == Some(b"1")
                && a.get(b"ht".as_slice()) == b.get(b"ht".as_slice())
        }
        Some(h) => {
            get(b"ht").and_then(|v| std::str::from_utf8(v).ok()?.parse::<f64>().ok()) == Some(h)
                && get(b"customHeight") == Some(b"1")
                && get(b"hidden").is_none()
        }
        None => get(b"ht").is_none() && get(b"customHeight").is_none() && get(b"hidden").is_none(),
    };
    if !ok {
        return Err(format!("row {r} does not have height {h:?}"));
    }
    Ok(())
}

const CHUNK: usize = 4096;

/// Length of the common prefix of `a` and `b` (compared a block at a time).
fn common_prefix(a: &[u8], b: &[u8]) -> usize {
    let n = a.len().min(b.len());
    let mut i = 0;
    while i + CHUNK <= n && a[i..i + CHUNK] == b[i..i + CHUNK] {
        i += CHUNK;
    }
    while i < n && a[i] == b[i] {
        i += 1;
    }
    i
}

/// Length of the common suffix of `a` and `b`.
fn common_suffix(a: &[u8], b: &[u8]) -> usize {
    let n = a.len().min(b.len());
    let (la, lb) = (a.len(), b.len());
    let mut i = 0;
    while i + CHUNK <= n && a[la - i - CHUNK..la - i] == b[lb - i - CHUNK..lb - i] {
        i += CHUNK;
    }
    while i < n && a[la - i - 1] == b[lb - i - 1] {
        i += 1;
    }
    i
}

/// Offset of the last start tag `<name` at or before `at`.
fn rfind_tag(hay: &[u8], name: &[u8], at: usize) -> Option<usize> {
    let mut p = at.min(hay.len().saturating_sub(1));
    loop {
        if hay[p] == b'<'
            && hay[p + 1..].starts_with(name)
            && matches!(
                hay.get(p + 1 + name.len()),
                Some(b' ' | b'>' | b'/' | b'\t' | b'\r' | b'\n')
            )
        {
            return Some(p);
        }
        if p == 0 {
            return None;
        }
        p -= 1;
    }
}

/// Text before the first row tag, then each row tag with the text after it.
type RowPieces<'a> = (&'a [u8], Vec<(&'a [u8], &'a [u8])>);

/// Splits `body` at its `<row` start tags.
fn row_pieces(body: &[u8]) -> Result<RowPieces<'_>, String> {
    let mut out = Vec::new();
    let Some(mut at) = find_tag(body, b"row", 0) else {
        return Ok((body, out));
    };
    let lead = &body[..at];
    loop {
        let end = tag_end(body, at).ok_or("unterminated <row> tag")?;
        let next = find_tag(body, b"row", end).unwrap_or(body.len());
        out.push((&body[at..end], &body[end..next]));
        if next == body.len() {
            break;
        }
        at = next;
    }
    Ok((lead, out))
}

fn check_sheet(orig: &[u8], out: &[u8], want: &Want<'_>) -> Result<(), String> {
    let a = sheet_head(orig).ok_or("the original sheet has no <sheetData>")?;
    let b = sheet_head(out).ok_or("the patched sheet has no <sheetData>")?;
    if orig[..a.cols.start] != out[..b.cols.start]
        || orig[a.cols.end..a.sheet_data] != out[b.cols.end..b.sheet_data]
    {
        return Err("the sheet head changed outside <cols>".into());
    }
    let (old_cols, new_cols) = (&orig[a.cols.clone()], &out[b.cols.clone()]);
    match want.cols {
        Some(check) => check_cols(old_cols, new_cols, check)?,
        None if old_cols != new_cols => {
            return Err("<cols> changed but no column was to".into());
        }
        None => {}
    }

    // Rows: the first and last differing bytes bound the window; widened to whole tags,
    // both windows must split into the same text between row tags.
    let (x, y) = (&orig[a.sheet_data..], &out[b.sheet_data..]);
    let pre = common_prefix(x, y);
    if pre == x.len() && pre == y.len() {
        return Ok(());
    }
    let suf = common_suffix(x, y).min(x.len() - pre).min(y.len() - pre);
    // Back to the start of the row tag holding the first difference.
    let start = rfind_tag(x, b"row", pre).ok_or("<sheetData> changed outside the row tags")?;
    // Forward past the end of the row tag holding the last difference.
    let end_of = |s: &[u8], last: usize| -> Result<usize, String> {
        let mut k = start;
        loop {
            let Some(t) = find_tag(s, b"row", k) else {
                return Ok(s.len());
            };
            let e = tag_end(s, t).ok_or("unterminated <row> tag")?;
            if e >= last {
                return Ok(e);
            }
            k = e;
        }
    };
    let ex = end_of(x, x.len() - suf)?;
    let ey = end_of(y, y.len() - suf)?;
    let (la, pa) = row_pieces(&x[start..ex])?;
    let (lb, pb) = row_pieces(&y[start..ey])?;
    if la != lb || pa.len() != pb.len() {
        return Err("<sheetData> changed outside the row tags".into());
    }
    for ((ta, ra), (tb, rb)) in pa.iter().zip(&pb) {
        if ra != rb {
            return Err("cells changed".into());
        }
        if ta != tb {
            check_row(ta, tb, want.row)?;
        }
    }
    if x[ex..] != y[ey..] {
        return Err("<sheetData> changed after the resized rows".into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "gate_sizes_tests.rs"]
mod tests;
