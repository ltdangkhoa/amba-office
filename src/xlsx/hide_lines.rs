//! Rows and columns hidden and shown again, each with the size it had.
//!
//! A hidden row or column keeps its height or width in the file (`hidden="1"` beside it), so that it
//! comes back as it was. One whose size is 0, as older programs hide it, comes back with the size of
//! the sheet.
//!
//! Rows hidden down to the end of the sheet are not written one by one: the sheet says that a row it
//! does not list is hidden (`zeroHeight`), and lists the ones above.

use std::ops::RangeInclusive;

use super::cells::{read_cols, write_spans, MAX_CELLS_PER_OP};
use super::size_patch::{
    find_tag, row_number, sheet_head, tag_attrs, tag_end, PatchedSheet, RawAttrs,
};
use super::{fmt_num, insert_ordered, EResult, Workbook};
use crate::verifier::refs::letters_to_col;
use crate::verifier::xml::{self, El, Node};

/// The last column and row of a sheet, from 0.
const MAX_COL: u32 = 16_383;
const MAX_ROW: u32 = 1_048_575;

/// The width of a column of a sheet that gives none, in characters.
const PLAIN_WIDTH: f64 = 9.140625;

fn truthy(v: Option<&str>) -> bool {
    matches!(v, Some("1" | "true"))
}

fn is_zero(v: Option<&str>) -> bool {
    v.and_then(|v| v.trim().parse::<f64>().ok()) == Some(0.0)
}

/// The 0-based columns of `B:D` or `B`.
pub(crate) fn cols_of(text: &str) -> EResult<RangeInclusive<u32>> {
    let bad = || format!("bad columns '{text}'");
    let col = |t: &str| letters_to_col(&t.trim().replace('$', "").to_ascii_uppercase());
    let (a, b) = text.split_once(':').unwrap_or((text, text));
    let (a, b) = (col(a).ok_or_else(bad)?, col(b).ok_or_else(bad)?);
    if a.max(b) > MAX_COL {
        return Err(bad());
    }
    Ok(a.min(b)..=a.max(b))
}

/// The 0-based rows of `3:5` or `3`.
pub(crate) fn rows_of(text: &str) -> EResult<RangeInclusive<u32>> {
    let bad = || format!("bad rows '{text}'");
    let row = |t: &str| {
        t.trim()
            .replace('$', "")
            .parse::<u32>()
            .ok()?
            .checked_sub(1)
    };
    let (a, b) = text.split_once(':').unwrap_or((text, text));
    let (a, b) = (row(a).ok_or_else(bad)?, row(b).ok_or_else(bad)?);
    if a.max(b) > MAX_ROW {
        return Err(bad());
    }
    Ok(a.min(b)..=a.max(b))
}

/// Whether `rows` go to the end of the sheet.
pub(crate) fn to_the_end(rows: &RangeInclusive<u32>) -> bool {
    *rows.end() == MAX_ROW
}

/// Hides or shows the 0-based `cols` in the `<cols>` of `root`. `width`: of a column without its own.
fn hide_cols(root: &mut El, cols: &RangeInclusive<u32>, hidden: bool, width: f64) {
    let (first, last) = (*cols.start() + 1, *cols.end() + 1);
    let mut out = vec![];
    // The next column that no span has covered yet.
    let mut next = first;
    let fresh = |a: u32, b: u32| {
        let e = El::new("col").with_attr("width", &fmt_num(width));
        (a, b, e.with_attr("hidden", "1"))
    };
    for (a, b, e) in read_cols(root) {
        if b < first || a > last {
            out.push((a, b, e));
            continue;
        }
        if hidden && next < a {
            out.push(fresh(next, a - 1));
        }
        next = next.max(b + 1);
        if a < first {
            out.push((a, first - 1, e.clone()));
        }
        if b > last {
            out.push((last + 1, b, e.clone()));
        }
        let mut e = e;
        if hidden {
            e.set("hidden", "1");
        } else {
            e.remove("hidden");
            if is_zero(e.get("width")) {
                e.set("width", &fmt_num(width));
                e.remove("customWidth");
            }
        }
        out.push((a.max(first), b.min(last), e));
    }
    if hidden && next <= last {
        out.push(fresh(next, last));
    }
    write_spans(root, out);
}

/// The width of a column without its own, from `sheetFormatPr`.
fn plain_width(get: impl Fn(&str) -> Option<String>) -> f64 {
    let width = get("defaultColWidth").and_then(|v| v.trim().parse::<f64>().ok());
    width.filter(|w| *w > 0.0).unwrap_or(PLAIN_WIDTH)
}

/// Hides or shows one `<row>`. `hidden_else`: the sheet hides a row that says nothing.
fn hide_row(row: &mut El, hidden: bool, hidden_else: bool) {
    if hidden {
        row.set("hidden", "1");
        return;
    }
    if hidden_else {
        row.set("hidden", "0");
    } else {
        row.remove("hidden");
    }
    if is_zero(row.get("ht")) {
        row.remove("ht");
        row.remove("customHeight");
    }
}

impl Workbook {
    /// Hides the 0-based columns `cols` of worksheet `part`, or shows them with the width they had.
    pub fn set_cols_hidden(
        &mut self,
        part: &str,
        cols: RangeInclusive<u32>,
        hidden: bool,
    ) -> EResult<()> {
        let d = self.doc(part)?;
        let width = plain_width(|k| Some(d.root.child("sheetFormatPr")?.get(k)?.to_string()));
        hide_cols(&mut d.root, &cols, hidden, width);
        self.touch(part);
        Ok(())
    }

    /// Hides the 0-based rows `rows` of worksheet `part`, or shows them with the height they had.
    pub fn set_row_range_hidden(
        &mut self,
        part: &str,
        rows: RangeInclusive<u32>,
        hidden: bool,
    ) -> EResult<()> {
        let d = self.doc(part)?;
        let format = d.root.child("sheetFormatPr");
        let before = format.is_some_and(|f| truthy(f.get("zeroHeight")));
        // What a row that the sheet does not list is, before and after.
        let after = if to_the_end(&rows) { hidden } else { before };
        let sd = d
            .root
            .child_mut("sheetData")
            .ok_or("worksheet has no sheetData")?;
        let number = |e: &El| Some(e.get("r")?.trim().parse::<u32>().ok()?.saturating_sub(1));

        // Rows the sheet does not list yet and that would be the wrong way then.
        let listed: std::collections::HashSet<u32> = sd.els().filter_map(number).collect();
        let (mut fresh, mut left) = (vec![], 0usize);
        let mut list = |range: RangeInclusive<u32>, hide: bool| {
            for r in range.filter(|r| !listed.contains(r)) {
                left += 1;
                if left > MAX_CELLS_PER_OP {
                    return;
                }
                fresh.push((r, hide));
            }
        };
        if !to_the_end(&rows) && hidden != after {
            list(rows.clone(), hidden);
        }
        if before != after && *rows.start() > 0 {
            list(0..=*rows.start() - 1, before);
        }
        if left > MAX_CELLS_PER_OP {
            return Err(format!(
                "more than {MAX_CELLS_PER_OP} empty rows to hide or show at once"
            ));
        }
        for row in sd.els_mut() {
            match number(row) {
                Some(r) if rows.contains(&r) => hide_row(row, hidden, after),
                // It said nothing, which now means the other thing.
                Some(_) if before != after && row.get("hidden").is_none() => {
                    row.set("hidden", if before { "1" } else { "0" });
                }
                _ => {}
            }
        }
        if !fresh.is_empty() {
            let new = |(r, hide): (u32, bool)| {
                let row = El::new("row").with_attr("r", &(r + 1).to_string());
                (
                    r,
                    Node::El(row.with_attr("hidden", if hide { "1" } else { "0" })),
                )
            };
            let mut all: Vec<(u32, Node)> = fresh.into_iter().map(new).collect();
            let mut at = 0;
            for n in std::mem::take(&mut sd.children) {
                if let Node::El(e) = &n {
                    at = number(e).unwrap_or(at);
                }
                all.push((at, n));
            }
            // Stable: the text between two rows stays behind its row.
            all.sort_by_key(|(r, _)| *r);
            sd.children = all.into_iter().map(|(_, n)| n).collect();
        }
        if !after {
            // A row that says nothing more is left out.
            sd.children.retain(|n| {
                !matches!(n, Node::El(row) if row.els().next().is_none()
                    && row.attrs.iter().all(|(k, _)| k == "r" || k == "spans"))
            });
        }
        if before != after {
            if d.root.child("sheetFormatPr").is_none() {
                let plain = El::new("sheetFormatPr").with_attr("defaultRowHeight", "15");
                insert_ordered(&mut d.root, plain, &["cols", "sheetData"]);
            }
            let format = d
                .root
                .child_mut("sheetFormatPr")
                .ok_or("worksheet has no sheetFormatPr")?;
            if after {
                format.set("zeroHeight", "1");
            } else {
                format.remove("zeroHeight");
            }
        }
        self.touch(part);
        Ok(())
    }
}

/// Rows or columns (0-based) of one sheet that are hidden or shown together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HiddenLines {
    /// Rows.
    Rows(RangeInclusive<u32>),
    /// Columns.
    Cols(RangeInclusive<u32>),
}

/// The attribute `k` of the sheet's `<sheetFormatPr>`, in the text before its cells.
fn format_attr(head: &[u8], k: &str) -> Option<String> {
    let at = find_tag(head, b"sheetFormatPr", 0)?;
    let (attrs, _) = tag_attrs(&head[at..tag_end(head, at)?]).ok()?;
    let (_, v) = attrs.into_iter().find(|(key, _)| key == k.as_bytes())?;
    String::from_utf8(v).ok()
}

fn row_tag(attrs: &RawAttrs, empty: bool) -> Vec<u8> {
    let mut out = b"<row".to_vec();
    for (k, v) in attrs {
        out.push(b' ');
        out.extend_from_slice(k);
        out.extend_from_slice(b"=\"");
        out.extend_from_slice(v);
        out.push(b'"');
    }
    out.extend_from_slice(if empty { b"/>" } else { b">" });
    out
}

/// Hides or shows `lines` in the text of a worksheet: only `<cols>` or the start tags of the rows
/// change. `Ok(None)`: the engine has to do it, because rows have to be added or the sheet hides the rows it does not
/// list.
pub fn patch_hidden(
    xml: &[u8],
    lines: &HiddenLines,
    hidden: bool,
) -> EResult<Option<PatchedSheet>> {
    let Some(head) = sheet_head(xml) else {
        return Ok(None);
    };
    let mut out = Vec::with_capacity(xml.len() + 4096);
    let rows = match lines {
        HiddenLines::Cols(cols) => {
            let mut root = El::new("worksheet");
            if !head.cols.is_empty() {
                let doc =
                    xml::parse(&xml[head.cols.clone()]).map_err(|e| format!("<cols>: {e}"))?;
                root.children.push(Node::El(doc.root));
            }
            let width = plain_width(|k| format_attr(&xml[..head.sheet_data], k));
            hide_cols(&mut root, cols, hidden, width);
            let mut new = String::new();
            if let Some(el) = root.child("cols") {
                xml::write_el(el, &mut new);
            }
            out.extend_from_slice(&xml[..head.cols.start]);
            out.extend_from_slice(new.as_bytes());
            out.extend_from_slice(&xml[head.cols.end..]);
            return Ok(Some(PatchedSheet {
                xml: out,
                cols_xml: Some(new.into_bytes()),
                row_tags: vec![],
            }));
        }
        HiddenLines::Rows(rows) => rows,
    };
    let zero = format_attr(&xml[..head.sheet_data], "zeroHeight");
    if truthy(zero.as_deref()) || (hidden && to_the_end(rows)) {
        return Ok(None);
    }
    let (mut at, mut copied) = (head.sheet_data, 0);
    let mut row_tags = vec![];
    let mut next = *rows.start() + 1;
    while let Some(start) = find_tag(xml, b"row", at) {
        let end = tag_end(xml, start).ok_or("unterminated <row> tag")?;
        at = end;
        let Some(r) = row_number(&xml[start..end]) else {
            return Ok(None);
        };
        if r <= *rows.start() {
            continue;
        }
        if r > *rows.end() + 1 {
            break;
        }
        if hidden && r != next {
            return Ok(None); // a row that is not there yet
        }
        next = r + 1;
        let (mut attrs, empty) = tag_attrs(&xml[start..end])?;
        let zero = attrs
            .iter()
            .any(|(k, v)| k == b"ht" && is_zero(std::str::from_utf8(v).ok()));
        attrs.retain(|(k, _)| match k.as_slice() {
            b"hidden" => hidden,
            b"ht" | b"customHeight" => hidden || !zero,
            _ => true,
        });
        if hidden {
            match attrs.iter_mut().find(|(k, _)| k == b"hidden") {
                Some(a) => a.1 = b"1".to_vec(),
                None => attrs.push((b"hidden".to_vec(), b"1".to_vec())),
            }
        }
        let tag = row_tag(&attrs, empty);
        out.extend_from_slice(&xml[copied..start]);
        out.extend_from_slice(&tag);
        row_tags.push((r, tag));
        copied = end;
    }
    if hidden && next != *rows.end() + 2 {
        return Ok(None);
    }
    out.extend_from_slice(&xml[copied..]);
    Ok(Some(PatchedSheet {
        xml: out,
        cols_xml: None,
        row_tags,
    }))
}

#[cfg(test)]
#[path = "hide_lines_tests.rs"]
mod tests;
