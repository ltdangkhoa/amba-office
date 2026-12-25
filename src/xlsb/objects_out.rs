//! Parts of a worksheet that a row or column edit moves besides its own records (BIN32):
//! the drawing (pictures, charts, shapes: `xl/drawings/drawingN.xml`, XML even in `.xlsb`),
//! the series formulas of charts (`xl/charts/chartN.xml`), tables (`xl/tables/tableN.bin`)
//! and the binary cell index, which is dropped.
//!
//! The XML parts are edited as text: only the numbers of anchor rows and columns and the
//! text of `<c:f>` formulas change, every other byte stays. Anchors follow the same rules
//! as the `.xlsx` path (`xlsx/related.rs`): a corner at or below an inserted row moves, the
//! bottom corner of an anchor starting there too; a corner on deleted rows lands on the
//! first row after them, so an anchor wholly on deleted rows shrinks; offsets are kept.
//! Chart formulas go through [`refs::edit_formula`] like the `.xlsx` path's.
//!
//! A table (BrtBeginList) range follows [`refs::edit_area`]: an insert inside it grows it.
//! Refused: an edit that deletes the header row or every data row, a column edit inside
//! the table (its columns would change), tables with formulas, sort state or any record
//! not listed in [`TABLE_RECORDS`].
//!
//! The binary index (`binaryIndexN.bin`, [MS-XLSB] 2.1.7.10) holds stream offsets of the
//! sheet's rows; it is optional, so a sheet whose records a structural save rewrites loses
//! it (part, relationship and content type) and Excel rebuilds it.

use crate::verifier::refs::{self, Axis, RefEdit, REF_ERR};

use super::records::{self, put_record};

const BEGIN_LIST: u16 = 0x0157;
const AFILTER: u16 = 0x00A1;
/// Records a table part may hold for its range to move: AC begin/end and future records,
/// list begin/end, columns, the autofilter without filter columns, the table style.
const TABLE_RECORDS: [u16; 12] = [
    0x0025, 0x0026, 0x0C00, 0x0157, 0x0158, 0x0159, 0x015A, 0x015B, 0x015C, 0x00A1, 0x00A2, 0x0201,
];

/// Relationship kinds of a worksheet whose parts a row or column edit can carry.
const MOVABLE_RELS: [&str; 8] = [
    "printerSettings",
    "hyperlink",
    "comments",
    "vmlDrawing",
    "xlBinaryIndex",
    "drawing",
    "table",
    // Pivot tables move with their sheet (`pivots_out`).
    "pivotTable",
];

/// Why a sheet with these relationship types cannot take a row or column edit, if so.
pub(super) fn blocked_by(types: &[String]) -> Option<String> {
    let kind = |t: &str| t.rsplit('/').next().unwrap_or(t).to_string();
    let stuck: Vec<String> = types
        .iter()
        .map(|t| kind(t))
        .filter(|k| !MOVABLE_RELS.contains(&k.as_str()))
        .collect();
    let first = stuck.first()?;
    Some(match first.as_str() {
        "threadedComment" => "threaded comments".into(),
        k => format!("related parts ({k})"),
    })
}

pub(super) fn is_index_type(t: &str) -> bool {
    t.ends_with("/xlBinaryIndex")
}

/// The relationships text without its binary index relationship; `None` when it has none.
pub(super) fn without_index_rel(rels: &str) -> Option<String> {
    let at = rels.find("relationships/xlBinaryIndex\"")?;
    let start = rels[..at].rfind("<Relationship")?;
    let end = at + rels[at..].find("/>")? + 2;
    let mut out = rels.to_string();
    out.replace_range(start..end, "");
    Some(out)
}

/// The content types text without the override of the part `index` (no leading `/`).
pub(super) fn without_index_type(types: &str, index: &str) -> String {
    let attr = format!("PartName=\"/{}\"", index.replace('&', "&amp;"));
    let mut out = types.to_string();
    if let Some(at) = out.find(&attr) {
        if let (Some(start), Some(end)) = (out[..at].rfind("<Override"), out[at..].find("/>")) {
            out.replace_range(start..at + end + 2, "");
        }
    }
    out
}

/// One element found by [`find_el`]: the byte offsets of `<`, the end of the open tag, the
/// start of the close tag and its end.
#[derive(Clone, Copy)]
struct El {
    start: usize,
    inner: usize,
    close: usize,
    end: usize,
}

/// The first element with local name `local` in `xml[lo..hi]` (any prefix).
fn find_el(xml: &str, local: &str, lo: usize, hi: usize) -> Option<El> {
    let mut i = lo;
    while let Some(p) = xml[i..hi].find('<') {
        let s = i + p;
        i = s + 1;
        let rest = &xml[s + 1..hi];
        if rest.starts_with(['/', '?', '!']) {
            continue;
        }
        let name_end = rest.find(|c: char| c == '>' || c == '/' || c.is_whitespace())?;
        let name = &rest[..name_end];
        if name.rsplit(':').next() != Some(local) {
            continue;
        }
        let inner = s + 1 + rest.find('>')? + 1;
        if xml[..inner].ends_with("/>") {
            return Some(El {
                start: s,
                inner,
                close: inner,
                end: inner,
            });
        }
        let tag = format!("</{name}>");
        let close = inner + xml[inner..hi].find(&tag)?;
        return Some(El {
            start: s,
            inner,
            close,
            end: close + tag.len(),
        });
    }
    None
}

/// Every element named `local` in `xml[lo..hi]`.
fn all_els(xml: &str, local: &str, lo: usize, hi: usize) -> Vec<El> {
    let mut out = Vec::new();
    let mut at = lo;
    while let Some(e) = find_el(xml, local, at, hi) {
        at = e.end.max(e.start + 1);
        out.push(e);
    }
    out
}

/// A corner of an anchor: the element holding the row (or column) number.
fn corner(xml: &str, side: &str, key: &str, a: El) -> Option<(El, u32)> {
    let s = find_el(xml, side, a.inner, a.close)?;
    let k = find_el(xml, key, s.inner, s.close)?;
    let v = xml[k.inner..k.close].trim().parse().ok()?;
    Some((k, v))
}

/// The anchors (two-cell and one-cell) of a drawing, in document order.
fn anchors(xml: &str) -> Vec<El> {
    let mut out = all_els(xml, "twoCellAnchor", 0, xml.len());
    out.extend(all_els(xml, "oneCellAnchor", 0, xml.len()));
    out.sort_by_key(|e| e.start);
    out
}

/// The new (from, to) row or column of an anchor under `edit`, as the `.xlsx` path moves it.
pub(super) fn moved_corners(from: u32, to: Option<u32>, edit: &RefEdit) -> (u32, Option<u32>) {
    match edit {
        RefEdit::Insert { at, n, .. } => {
            let f = if from >= *at { from + n } else { from };
            let t = to.map(|t| if from >= *at || t >= *at { t + n } else { t });
            (f, t)
        }
        RefEdit::Delete { at, n, .. } => {
            let m = |v: u32| refs::delete_index(v, *at, *n).unwrap_or(*at);
            (m(from), to.map(m))
        }
        _ => (from, to),
    }
}

fn axis_of(edit: &RefEdit) -> Option<Axis> {
    match edit {
        RefEdit::Insert { axis, .. } | RefEdit::Delete { axis, .. } => Some(*axis),
        _ => None,
    }
}

/// The drawing with its anchors moved by `edit`; `None` when none moved.
pub(super) fn moved_anchors(xml: &str, edit: &RefEdit) -> Option<String> {
    let key = if axis_of(edit)? == Axis::Row {
        "row"
    } else {
        "col"
    };
    let mut patches: Vec<(El, u32)> = Vec::new();
    for a in anchors(xml) {
        let Some((fk, from)) = corner(xml, "from", key, a) else {
            continue;
        };
        let to = corner(xml, "to", key, a);
        let (nf, nt) = moved_corners(from, to.map(|t| t.1), edit);
        if nf != from {
            patches.push((fk, nf));
        }
        if let (Some((tk, t)), Some(nt)) = (to, nt) {
            if nt != t {
                patches.push((tk, nt));
            }
        }
    }
    if patches.is_empty() {
        return None;
    }
    patches.sort_by_key(|p| std::cmp::Reverse(p.0.start));
    let mut out = xml.to_string();
    for (k, v) in patches {
        out.replace_range(k.inner..k.close, &v.to_string());
    }
    Some(out)
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn escape(s: &str) -> String {
    crate::xml_chars::clean(s)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The formulas of a chart part (`<c:f>` texts), unescaped, with their elements.
fn chart_formulas(xml: &str) -> Vec<(El, String)> {
    all_els(xml, "f", 0, xml.len())
        .into_iter()
        .map(|e| (e, unescape(&xml[e.inner..e.close])))
        .collect()
}

/// The chart with its series formulas moved by `edit`; `None` when none changed.
pub(super) fn moved_chart(xml: &str, edit: &RefEdit) -> Option<String> {
    let mut out = xml.to_string();
    let mut changed = false;
    for (e, f) in chart_formulas(xml).into_iter().rev() {
        let n = refs::edit_formula(&f, edit, None);
        if n != f {
            out.replace_range(e.inner..e.close, &escape(&n));
            changed = true;
        }
    }
    changed.then_some(out)
}

/// The (first row, last row, first col, last col) at `body[0..16]`.
fn rfx(body: &[u8]) -> Option<[u32; 4]> {
    let u = |i: usize| Some(u32::from_le_bytes(body.get(i..i + 4)?.try_into().ok()?));
    Some([u(0)?, u(4)?, u(8)?, u(12)?])
}

fn area_text(r: [u32; 4]) -> String {
    let c = |row, col| {
        refs::fmt_cell(&refs::CellRef {
            row,
            col,
            abs_col: false,
            abs_row: false,
        })
    };
    format!("{}:{}", c(r[0], r[2]), c(r[1], r[3]))
}

fn parse_area(s: &str) -> Option<[u32; 4]> {
    let (a, b) = s.split_once(':')?;
    let (a, b) = (refs::parse_cell(a)?, refs::parse_cell(b)?);
    Some([a.row, b.row, a.col, b.col])
}

/// A table's range moved by `edit`, or why the edit cannot move it.
pub(super) fn moved_table_range(
    r: [u32; 4],
    header: bool,
    totals: bool,
    edit: &RefEdit,
) -> Result<[u32; 4], String> {
    let Some(axis) = axis_of(edit) else {
        return Ok(r);
    };
    let (at, n, insert) = match edit {
        RefEdit::Insert { at, n, .. } => (*at, *n, true),
        RefEdit::Delete { at, n, .. } => (*at, *n, false),
        _ => return Ok(r),
    };
    let (lo, hi) = if axis == Axis::Row {
        (r[0], r[1])
    } else {
        (r[2], r[3])
    };
    if axis == Axis::Col && (insert && at > lo && at <= hi || !insert && at <= hi && at + n > lo) {
        return Err("columns of a table".into());
    }
    if axis == Axis::Row && !insert && header && at <= lo && at + n > lo {
        return Err("the header row of a table".into());
    }
    let moved = refs::edit_area(&area_text(r), edit, true);
    let out = (moved != REF_ERR)
        .then(|| parse_area(&moved))
        .flatten()
        .ok_or("every row of a table")?;
    let rows = out[1] + 1 - out[0];
    if rows <= u32::from(header) + u32::from(totals) {
        return Err("every data row of a table".into());
    }
    Ok(out)
}

/// The table part with its range (and its autofilter's) moved by `edit`; `None` when
/// unchanged, or why it cannot move.
pub(super) fn moved_table(data: &[u8], edit: &RefEdit) -> Result<Option<Vec<u8>>, String> {
    let recs = records::all(data).map_err(|e| e.to_string())?;
    let mut flags = (true, false);
    let mut out = Vec::with_capacity(data.len());
    let mut changed = false;
    for r in &recs {
        if !TABLE_RECORDS.contains(&r.rt) {
            return Err(format!(
                "a table with formulas or sort state (0x{:04X})",
                r.rt
            ));
        }
        let body = &data[r.body.clone()];
        if r.rt == BEGIN_LIST && body.len() >= 32 {
            let u = |i: usize| u32::from_le_bytes([body[i], body[i + 1], body[i + 2], body[i + 3]]);
            flags = (u(24) > 0, u(28) > 0);
        }
        if matches!(r.rt, BEGIN_LIST | AFILTER) {
            let old = rfx(body).ok_or("a table record is truncated")?;
            let new = moved_table_range(old, flags.0, flags.1, edit)?;
            if new != old {
                let mut b = body.to_vec();
                for (k, v) in new.iter().enumerate() {
                    b[4 * k..4 * k + 4].copy_from_slice(&v.to_le_bytes());
                }
                put_record(&mut out, r.rt, &b);
                changed = true;
                continue;
            }
        }
        out.extend_from_slice(&data[r.header.start..r.body.end]);
    }
    Ok(changed.then_some(out))
}

/// Gate: `after` is the drawing `before` with only its anchor rows and columns moved, as
/// `edits` (all on its sheet) move them. Read independently of [`moved_anchors`]: through
/// the XML parser, and the rest of the text compared with the numbers blanked.
pub(super) fn anchors_follow(before: &str, after: &str, edits: &[RefEdit]) -> Result<(), String> {
    let doc = |s: &str| crate::verifier::xml::parse(s.as_bytes()).map_err(|e| e.to_string());
    let corners = |s: &str| -> Result<Vec<[Option<u32>; 4]>, String> {
        let d = doc(s)?;
        let num = |a: &crate::verifier::xml::El, side: &str, key: &str| {
            a.child(side)
                .and_then(|p| p.child(key))
                .and_then(|x| x.text().trim().parse().ok())
        };
        Ok(d.root
            .els()
            .filter(|a| matches!(a.local(), "twoCellAnchor" | "oneCellAnchor"))
            .map(|a| {
                [
                    num(a, "from", "row"),
                    num(a, "to", "row"),
                    num(a, "from", "col"),
                    num(a, "to", "col"),
                ]
            })
            .collect())
    };
    let (mut want, got) = (corners(before)?, corners(after)?);
    for e in edits {
        let k = if axis_of(e) == Some(Axis::Row) { 0 } else { 2 };
        for c in want.iter_mut() {
            if let Some(f) = c[k] {
                let (nf, nt) = moved_corners(f, c[k + 1], e);
                (c[k], c[k + 1]) = (Some(nf), nt);
            }
        }
    }
    if want != got {
        return Err("the anchors did not follow their cells".into());
    }
    if blank_corners(before) != blank_corners(after) {
        return Err("more than the anchor rows and columns changed".into());
    }
    Ok(())
}

fn blank_corners(xml: &str) -> String {
    let mut out = xml.to_string();
    let mut spans: Vec<El> = Vec::new();
    for a in anchors(xml) {
        for side in ["from", "to"] {
            for key in ["row", "col"] {
                if let Some((k, _)) = corner(xml, side, key, a) {
                    spans.push(k);
                }
            }
        }
    }
    spans.sort_by_key(|k| std::cmp::Reverse(k.start));
    for k in spans {
        out.replace_range(k.inner..k.close, "");
    }
    out
}

/// Gate: `after` is the chart `before` with only its formulas changed, each as `edits`
/// move it.
pub(super) fn chart_follows(before: &str, after: &str, edits: &[RefEdit]) -> Result<(), String> {
    let (a, b) = (chart_formulas(before), chart_formulas(after));
    if a.len() != b.len() {
        return Err("the chart's formulas changed in number".into());
    }
    for ((_, f), (_, g)) in a.iter().zip(&b) {
        let want = edits
            .iter()
            .fold(f.clone(), |f, e| refs::edit_formula(&f, e, None));
        if &want != g {
            return Err(format!("the chart formula {f} became {g}, not {want}"));
        }
    }
    let rest = |s: &str, f: &[(El, String)]| {
        let mut out = s.to_string();
        for (e, _) in f.iter().rev() {
            out.replace_range(e.inner..e.close, "");
        }
        out
    };
    if rest(before, &a) != rest(after, &b) {
        return Err("more than the chart's formulas changed".into());
    }
    Ok(())
}

/// Gate: `after` is the table part `before` with only its ranges moved as `edits` move them.
pub(super) fn table_follows(before: &[u8], after: &[u8], edits: &[RefEdit]) -> Result<(), String> {
    let (a, b) = (
        records::all(before).map_err(|e| e.to_string())?,
        records::all(after).map_err(|e| e.to_string())?,
    );
    if a.len() != b.len() {
        return Err("the table's records changed in number".into());
    }
    let mut flags = (true, false);
    for (x, y) in a.iter().zip(&b) {
        let (p, q) = (&before[x.body.clone()], &after[y.body.clone()]);
        if x.rt != y.rt || p.len() != q.len() {
            return Err("a table record changed".into());
        }
        if x.rt == BEGIN_LIST && p.len() >= 32 {
            flags = (p[24..28] != [0; 4], p[28..32] != [0; 4]);
        }
        let ranged = matches!(x.rt, BEGIN_LIST | AFILTER);
        if ranged {
            let mut want = rfx(p).ok_or("a table record is truncated")?;
            for e in edits {
                want = moved_table_range(want, flags.0, flags.1, e)?;
            }
            if Some(want) != rfx(q) {
                return Err("the table's range did not follow its cells".into());
            }
        }
        let skip = if ranged { 16 } else { 0 };
        if p[skip..] != q[skip..] {
            return Err("a table record changed beyond its range".into());
        }
    }
    Ok(())
}
