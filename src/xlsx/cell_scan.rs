//! Byte-level reading of an unprefixed worksheet part for the cell splice
//! ([`super::cell_patch`]) and its scoped gate ([`crate::gate_cells`]): the `<row>` elements
//! with their offsets, the `<c>` elements of a row, and what a cell holds (type, formula,
//! cached value), without building a tree of the sheet.

use std::ops::Range;

use crate::verifier::refs;

use super::size_patch::{find, find_tag, tag_end};

/// The raw value of attribute `name` in the start tag `tag` (entities not expanded).
pub(crate) fn attr<'a>(tag: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    let mut i = 1;
    while i < tag.len() && !matches!(tag[i], b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/') {
        i += 1;
    }
    loop {
        while i < tag.len() && tag[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= tag.len() || matches!(tag[i], b'>' | b'/') {
            return None;
        }
        let k = i;
        while i < tag.len() && !matches!(tag[i], b'=' | b' ' | b'\t' | b'\r' | b'\n') {
            i += 1;
        }
        let key = &tag[k..i];
        while i < tag.len() && tag[i].is_ascii_whitespace() {
            i += 1;
        }
        if tag.get(i) != Some(&b'=') {
            return None;
        }
        i += 1;
        while i < tag.len() && tag[i].is_ascii_whitespace() {
            i += 1;
        }
        let q = *tag.get(i)?;
        if q != b'"' && q != b'\'' {
            return None;
        }
        let vs = i + 1;
        let ve = vs + tag[vs..].iter().position(|&b| b == q)?;
        if key == name {
            return Some(&tag[vs..ve]);
        }
        i = ve + 1;
    }
}

/// XML text or attribute bytes with entities expanded.
pub(crate) fn unescape(raw: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(raw).ok()?;
    if !s.contains('&') {
        return Some(s.to_string());
    }
    quick_xml::escape::unescape(s).ok().map(|c| c.into_owned())
}

/// One `<row>` element of `<sheetData>`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RowLoc {
    /// 1-based `r`.
    pub r: u32,
    /// Offset of `<row`.
    pub start: usize,
    /// End of the start tag.
    pub open_end: usize,
    /// End of the element (after `</row>`, or the start tag when self-closing).
    pub end: usize,
}

impl RowLoc {
    /// The bytes between the start and the end tag (empty for `<row/>`).
    pub(crate) fn body(&self) -> Range<usize> {
        if self.end == self.open_end {
            self.open_end..self.open_end
        } else {
            self.open_end..self.end - b"</row>".len()
        }
    }

    pub(crate) fn is_empty_tag(&self) -> bool {
        self.end == self.open_end
    }
}

/// The rows of a worksheet part.
#[derive(Debug)]
pub(crate) struct SheetRows {
    /// Offset of `<sheetData`.
    pub sheet_data: usize,
    /// The bytes inside `<sheetData>` (empty at the end of a self-closing `<sheetData/>`).
    pub body: Range<usize>,
    /// The rows, ascending by `r`.
    pub rows: Vec<RowLoc>,
}

impl SheetRows {
    /// The row with 1-based number `r`.
    pub(crate) fn row(&self, r: u32) -> Option<&RowLoc> {
        self.rows
            .binary_search_by_key(&r, |x| x.r)
            .ok()
            .map(|i| &self.rows[i])
    }

    /// Index of the first row numbered at least `r`.
    pub(crate) fn first_at_or_after(&self, r: u32) -> usize {
        self.rows.partition_point(|x| x.r < r)
    }
}

/// 1-based `r` of a row start tag, read without a parser.
fn row_r(tag: &[u8]) -> Option<u32> {
    std::str::from_utf8(attr(tag, b"r")?)
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// The rows of `xml`; `None` when the sheet has no `<sheetData>`, a row without `r`, rows out
/// of order or an unterminated element (the caller then uses the engine).
pub(crate) fn scan_rows(xml: &[u8]) -> Option<SheetRows> {
    let sheet_data = find_tag(xml, b"sheetData", 0)?;
    let open_end = tag_end(xml, sheet_data)?;
    if xml[open_end - 2] == b'/' {
        return Some(SheetRows {
            sheet_data,
            body: open_end..open_end,
            rows: Vec::new(),
        });
    }
    let close = find(xml, b"</sheetData>", open_end)?;
    let parts = row_runs(xml, open_end..close);
    let found: Vec<Option<Vec<RowLoc>>> = std::thread::scope(|s| {
        let hs: Vec<_> = parts
            .iter()
            .map(|r| s.spawn(move || rows_in(xml, r.clone())))
            .collect();
        hs.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    let mut rows: Vec<RowLoc> = Vec::new();
    for part in found {
        let part = part?;
        if let (Some(a), Some(b)) = (rows.last(), part.first()) {
            if b.r <= a.r {
                return None;
            }
        }
        rows.extend(part);
    }
    Some(SheetRows {
        sheet_data,
        body: open_end..close,
        rows,
    })
}

/// The `<row>` elements in `range` of `xml` (a run of whole rows inside `<sheetData>`), in
/// increasing order; `None` for a row without a number, out of order or unterminated.
pub(crate) fn rows_in(xml: &[u8], range: Range<usize>) -> Option<Vec<RowLoc>> {
    let hay = &xml[..range.end];
    let mut rows = Vec::new();
    let mut at = range.start;
    let mut last = 0u32;
    while let Some(start) = find_tag(hay, b"row", at) {
        let oe = tag_end(hay, start)?;
        let r = row_r(&xml[start..oe])?;
        if r <= last {
            return None;
        }
        last = r;
        let end = if xml[oe - 2] == b'/' {
            oe
        } else {
            find(hay, b"</row>", oe)? + b"</row>".len()
        };
        rows.push(RowLoc {
            r,
            start,
            open_end: oe,
            end,
        });
        at = end;
    }
    Some(rows)
}

/// Bytes per run of [`row_runs`]: below this a sheet is read on one thread.
const RUN: usize = 8 << 20;

/// `body` cut into a few runs of whole rows (each cut at a `<row` start tag), so the rows
/// and formulas of a large sheet are read on several threads.
pub(crate) fn row_runs(xml: &[u8], body: Range<usize>) -> Vec<Range<usize>> {
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 8);
    let n = (body.len() / RUN).clamp(1, threads);
    let hay = &xml[..body.end];
    let mut cuts = vec![body.start];
    for k in 1..n {
        let at = body.start + body.len() / n * k;
        match find_tag(hay, b"row", at.max(*cuts.last().unwrap_or(&0))) {
            Some(c) if c > *cuts.last().unwrap_or(&0) => cuts.push(c),
            _ => break,
        }
    }
    cuts.push(body.end);
    cuts.windows(2).map(|w| w[0]..w[1]).collect()
}

/// [`formula_cells`] of every run of [`row_runs`], read on several threads.
pub(crate) fn formula_cells_par(xml: &[u8], body: Range<usize>) -> Option<Vec<CellLoc>> {
    let parts = row_runs(xml, body);
    let found: Vec<Option<Vec<CellLoc>>> = std::thread::scope(|s| {
        let hs: Vec<_> = parts
            .iter()
            .map(|r| s.spawn(move || formula_cells(xml, r.clone())))
            .collect();
        hs.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    let mut out = Vec::new();
    for f in found {
        out.extend(f?);
    }
    Some(out)
}

/// The 1-based number of the row whose start tag begins at `start`.
pub(crate) fn row_number_at(xml: &[u8], start: usize) -> Option<u32> {
    let oe = tag_end(xml, start)?;
    row_r(&xml[start..oe])
}

/// One `<c>` element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CellLoc {
    /// 0-based row and column.
    pub row: u32,
    pub col: u32,
    /// Offset of `<c`.
    pub start: usize,
    /// End of the start tag.
    pub open_end: usize,
    /// End of the element.
    pub end: usize,
}

/// The `<c>` element starting at `start` (end of `hay` bounds the search).
pub(crate) fn cell_at(hay: &[u8], start: usize) -> Option<CellLoc> {
    let oe = tag_end(hay, start)?;
    let end = if hay[oe - 2] == b'/' {
        oe
    } else {
        find(hay, b"</c>", oe)? + b"</c>".len()
    };
    let r = refs::parse_cell(std::str::from_utf8(attr(&hay[start..oe], b"r")?).ok()?)?;
    Some(CellLoc {
        row: r.row,
        col: r.col,
        start,
        open_end: oe,
        end,
    })
}

/// The cells of `row` in `xml`, in file order; `None` when a cell has no (valid) `r` or is
/// not on that row.
pub(crate) fn row_cells(xml: &[u8], row: &RowLoc) -> Option<Vec<CellLoc>> {
    let body = row.body();
    let hay = &xml[..body.end];
    let mut out = Vec::new();
    let mut at = body.start;
    while let Some(s) = find_tag(hay, b"c", at) {
        let c = cell_at(hay, s)?;
        if c.row + 1 != row.r {
            return None;
        }
        at = c.end;
        out.push(c);
    }
    Some(out)
}

/// What a cell holds, as raw bytes of its part.
#[derive(Debug, Default)]
pub(crate) struct CellRaw<'a> {
    /// `t`.
    pub t: Option<&'a [u8]>,
    /// The cell has a `vm`: it shows a picture or a record, and its error stands for that.
    pub rich: bool,
    /// The `<f>` start tag and its text (escaped; empty for `<f/>`).
    pub f: Option<(&'a [u8], &'a [u8])>,
    /// The `<v>` text (escaped); `Some(b"")` for `<v/>`.
    pub v: Option<&'a [u8]>,
    /// The text of an inline string (`<is>`), expanded.
    pub inline: Option<String>,
}

/// Text of the element `<name …>…</name>` starting at `s` in `hay`: (start tag, text).
fn element_text<'a>(hay: &'a [u8], s: usize, name: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
    let oe = tag_end(hay, s)?;
    if hay[oe - 2] == b'/' {
        return Some((&hay[s..oe], &hay[oe..oe]));
    }
    let mut close = b"</".to_vec();
    close.extend_from_slice(name);
    close.push(b'>');
    let e = find(hay, &close, oe)?;
    Some((&hay[s..oe], &hay[oe..e]))
}

/// The content of cell `c` of `xml`.
pub(crate) fn read_cell<'a>(xml: &'a [u8], c: &CellLoc) -> CellRaw<'a> {
    let tag = &xml[c.start..c.open_end];
    let mut out = CellRaw {
        t: attr(tag, b"t"),
        rich: attr(tag, b"vm").is_some(),
        ..Default::default()
    };
    if c.end == c.open_end {
        return out;
    }
    let inner = &xml[..c.end - b"</c>".len()];
    let from = c.open_end;
    if let Some(s) = find_tag(inner, b"f", from) {
        out.f = element_text(inner, s, b"f");
    }
    if let Some(s) = find_tag(inner, b"v", from) {
        out.v = element_text(inner, s, b"v").map(|x| x.1);
    }
    if let Some(s) = find_tag(inner, b"is", from) {
        if let Some((_, body)) = element_text(inner, s, b"is") {
            let mut text = String::new();
            let mut at = 0;
            while let Some(t) = find_tag(body, b"t", at) {
                let Some((_, raw)) = element_text(body, t, b"t") else {
                    break;
                };
                text.push_str(&unescape(raw).unwrap_or_default());
                at = t + 2;
            }
            out.inline = Some(text);
        }
    }
    out
}

/// Whether the cell holds a value or a formula (an inline string, `<v>` or `<f>`).
pub(crate) fn has_content(raw: &CellRaw) -> bool {
    raw.f.is_some() || raw.v.is_some() || raw.inline.is_some()
}

/// The formula cells of the sheet body `body` of `xml`, in file order; `None` on a cell
/// without a valid `r`.
pub(crate) fn formula_cells(xml: &[u8], body: Range<usize>) -> Option<Vec<CellLoc>> {
    let hay = &xml[..body.end];
    let mut out = Vec::new();
    let mut at = body.start;
    while let Some(f) = find_tag(hay, b"f", at) {
        let start = rfind_cell(hay, f, body.start)?;
        let c = cell_at(hay, start)?;
        if c.end <= f {
            return None;
        }
        at = c.end;
        out.push(c);
    }
    Some(out)
}

/// Offset of the last `<c` start tag at or before `at` (and at or after `floor`).
fn rfind_cell(hay: &[u8], at: usize, floor: usize) -> Option<usize> {
    let mut p = at;
    loop {
        if hay[p] == b'<'
            && hay.get(p + 1) == Some(&b'c')
            && matches!(
                hay.get(p + 2),
                Some(b' ' | b'>' | b'/' | b'\t' | b'\r' | b'\n')
            )
        {
            return Some(p);
        }
        if p == floor {
            return None;
        }
        p -= 1;
    }
}

/// First row, first column, last row and last column of a range, 0-based.
pub(crate) type CellBox = (u32, u32, u32, u32);

/// The smallest range that holds `a` and `b`.
pub(crate) fn joined(a: Option<CellBox>, b: Option<CellBox>) -> Option<CellBox> {
    match (a, b) {
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))),
        (a, b) => a.or(b),
    }
}

/// The range from the first to the last `<c>` of `rows`, whatever they hold: what the engine
/// writes as `<dimension>`. Reads the first and the last cell of each row, on several threads.
/// `Some(None)`: no cell; `None`: a cell without a valid `r`.
pub(crate) fn cell_box(xml: &[u8], rows: &[RowLoc]) -> Option<Option<CellBox>> {
    let one = |part: &[RowLoc]| -> Option<Option<CellBox>> {
        let mut out = None;
        for row in part {
            let body = row.body();
            let hay = &xml[..body.end];
            let Some(first) = find_tag(hay, b"c", body.start) else {
                continue;
            };
            let last = rfind_cell(hay, body.end - 1, body.start)?;
            for at in [first, last] {
                let tag = &hay[at..tag_end(hay, at)?];
                let p = refs::parse_cell(std::str::from_utf8(attr(tag, b"r")?).ok()?)?;
                out = joined(out, Some((p.row, p.col, p.row, p.col)));
            }
        }
        Some(out)
    };
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 8);
    let size = rows.len().div_ceil(threads).max(4_096);
    if rows.len() <= size {
        return one(rows);
    }
    let found: Vec<_> = std::thread::scope(|s| {
        let hs: Vec<_> = rows.chunks(size).map(|p| s.spawn(move || one(p))).collect();
        hs.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    let mut out = None;
    for f in found {
        out = joined(out, f?);
    }
    Some(out)
}

/// The last 0-based column of `row` holding a value or formula, if any.
pub(crate) fn last_value_col(xml: &[u8], row: &RowLoc) -> Option<u32> {
    let body = row.body();
    if body.is_empty() {
        return None;
    }
    let mut at = body.end;
    while at > body.start {
        let s = rfind_cell(&xml[..body.end], at - 1, body.start)?;
        let c = cell_at(&xml[..body.end], s)?;
        let raw = read_cell(xml, &c);
        if has_content(&raw) {
            return Some(c.col);
        }
        at = s;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: &[u8] = br#"<?xml version="1.0"?><worksheet xmlns="m"><dimension ref="A1:C3"/><sheetData><row r="1" spans="1:3"><c r="A1" t="s"><v>0</v></c><c r="B1"><f>A1&amp;"x"</f><v>7</v></c></row><row r="3"/><row r="5"><c r="C5" s="2"/><c r="D5" t="inlineStr"><is><r><t>a</t></r><r><t xml:space="preserve"> b</t></r></is></c></row></sheetData><pageMargins/></worksheet>"#;

    #[test]
    fn rows_cells_and_values_are_read_from_bytes() {
        let s = scan_rows(SHEET).unwrap();
        assert_eq!(s.rows.iter().map(|r| r.r).collect::<Vec<_>>(), [1, 3, 5]);
        assert!(s.row(3).unwrap().is_empty_tag());
        let cells = row_cells(SHEET, s.row(1).unwrap()).unwrap();
        assert_eq!(cells.len(), 2);
        let b1 = read_cell(SHEET, &cells[1]);
        assert_eq!(b1.f.unwrap().1, br#"A1&amp;"x""#);
        assert_eq!(unescape(b1.f.unwrap().1).unwrap(), r#"A1&"x""#);
        assert_eq!(b1.v, Some(&b"7"[..]));
        let a1 = read_cell(SHEET, &cells[0]);
        assert_eq!(a1.t, Some(&b"s"[..]));
        let five = row_cells(SHEET, s.row(5).unwrap()).unwrap();
        assert_eq!(read_cell(SHEET, &five[1]).inline.as_deref(), Some("a b"));
        assert!(!has_content(&read_cell(SHEET, &five[0])));
        assert_eq!(last_value_col(SHEET, s.row(5).unwrap()), Some(3));
        assert_eq!(last_value_col(SHEET, s.row(3).unwrap()), None);
        let f = formula_cells(SHEET, s.body.clone()).unwrap();
        assert_eq!((f.len(), f[0].row, f[0].col), (1, 0, 1));
    }

    #[test]
    fn attributes_are_read_quote_aware() {
        assert_eq!(attr(br#"<c r="A1" s='3' t="s">"#, b"s"), Some(&b"3"[..]));
        assert_eq!(
            attr(br#"<c x="r=&quot;B2&quot;" r="A1">"#, b"r"),
            Some(&b"A1"[..])
        );
        assert_eq!(attr(br#"<c r = "A1"/>"#, b"r"), Some(&b"A1"[..]));
        assert_eq!(attr(br#"<c s="1"/>"#, b"r"), None);
    }

    #[test]
    fn rows_out_of_order_are_refused() {
        let bad = br#"<worksheet><sheetData><row r="2"/><row r="1"/></sheetData></worksheet>"#;
        assert!(scan_rows(bad).is_none());
        let no_r = br#"<worksheet><sheetData><row><c r="A1"/></row></sheetData></worksheet>"#;
        assert!(scan_rows(no_r).is_none());
    }
}
